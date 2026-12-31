"""The annotations handler, splitting the metadata attached to a type between the metadata known by its type handler and the rest."""

from __future__ import annotations

from collections.abc import Sequence
from typing import Any


class AnnotationsHandler:
    """Give access to the metadata attached to a type (using `Annotated` or `Field()`) that the type handler knows about.

    The metadata known by a type handler is defined by the `BaseTypeHandler.known_metadata` class variable.
    The remaining metadata (e.g. validators, or any object with a `__get_pydantic_core_schema__()` method) is
    applied by Pydantic *after* the type handler generated the core schema, in the order it was provided.

    As a consequence, the known metadata (e.g. constraints such as `Gt` or `MaxLen`) is applied directly to
    the core schema of the type, regardless of its position relative to the other metadata.
    """

    __slots__ = ('_annotations', '_known_metadata', '_known', '_remaining')

    def __init__(self, annotations: Sequence[Any], known_metadata: frozenset[type[Any]]) -> None:
        self._annotations = annotations
        self._known_metadata = known_metadata
        self._known: list[Any] | None = None
        self._remaining: list[Any] | None = None

    def iter_annotations(self) -> Sequence[Any]:
        """Return the metadata elements known by the type handler, in the order they were provided.

        Metadata classes used without being instantiated (e.g. `Strict` instead of `Strict()`) are instantiated.
        If the same kind of metadata is provided multiple times, all occurrences are returned (meaning the last one
        takes precedence if the type handler applies them in order).
        """
        if self._known is None:
            self._split_annotations()
        return self._known  # pyright: ignore[reportReturnType]

    @property
    def remaining_annotations(self) -> list[Any]:
        """The metadata elements *not* known by the type handler, in the order they were provided."""
        if self._remaining is None:
            self._split_annotations()
        return self._remaining  # pyright: ignore[reportReturnType]

    def _split_annotations(self) -> None:
        """Split the metadata elements between the ones known by the type handler and the remaining ones."""
        known: list[Any] = []
        remaining: list[Any] = []
        known_metadata = self._known_metadata

        for annotation in self._annotations:
            annotation_type = type(annotation)
            if annotation_type in known_metadata:
                known.append(annotation)
            elif annotation_type is type and annotation in known_metadata:
                # Some metadata classes can be used without being instantiated (e.g. `Annotated[int, Strict]`):
                known.append(annotation())
            else:
                remaining.append(annotation)

        self._known = known
        self._remaining = remaining


EMPTY_ANNOTATIONS_HANDLER = AnnotationsHandler((), frozenset())
EMPTY_ANNOTATIONS_HANDLER._known = []
EMPTY_ANNOTATIONS_HANDLER._remaining = []
