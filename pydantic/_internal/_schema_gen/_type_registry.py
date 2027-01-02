"""The registry of type handlers."""

from __future__ import annotations

from collections.abc import Callable
from typing import TYPE_CHECKING, Any, TypeVar

if TYPE_CHECKING:
    from pydantic._internal._schema_gen._type_handlers import BaseTypeHandler

HandlerClassT = TypeVar('HandlerClassT', bound='type[BaseTypeHandler]')


class TypeRegistry:
    """A registry of type handlers.

    Type handlers are registered using their `match_condition`. Handlers registered for an exact type
    are looked up first, then predicates are checked in registration order.
    """

    __slots__ = ('_types', '_predicates')

    def __init__(self) -> None:
        self._types: dict[Any, type[BaseTypeHandler]] = {}
        self._predicates: list[tuple[Callable[[Any], bool], type[BaseTypeHandler]]] = []

    def register(self, handler_class: HandlerClassT, /) -> HandlerClassT:
        """Register a type handler class, using its `match_condition`.

        Args:
            handler_class: The type handler class to register.

        Returns:
            The registered type handler class, unchanged.

        Example:
            ```python {test="skip" lint="skip"}
            @default_registry.register
            class UuidTypeHandler(TypeHandler):
                match_condition = TypeIs(UUID)

                def handle_type(self, type, annotations_handler):
                    return apply_constraints({'type': 'uuid'}, annotations_handler)
            ```
        """
        handler_class.match_condition.register(self, handler_class)
        return handler_class

    def register_type(self, tp: Any, handler_class: type[BaseTypeHandler]) -> None:
        """Register a type handler class for an exact type.

        If a handler class is already registered for the type, it is replaced.

        Args:
            tp: The type to register the handler class for (an unparameterized type, or the origin of a parameterized type).
            handler_class: The type handler class to use for the type.
        """
        self._types[tp] = handler_class

    def register_predicate(self, predicate: Callable[[Any], bool], handler_class: type[BaseTypeHandler]) -> None:
        """Register a type handler class for the types satisfying a predicate.

        Predicates are checked in registration order, so predicates registered first take priority.

        Args:
            predicate: A callable taking a type (unparameterized, or the origin of a parameterized type)
                and returning whether the handler class should be used for it.
            handler_class: The type handler class to use for the types satisfying the predicate.
        """
        self._predicates.append((predicate, handler_class))

    def get_handler(self, tp: Any) -> type[BaseTypeHandler] | None:
        """Get the handler class for `tp`, if any.

        The handler class registered for the exact type is returned first, if any. Otherwise, predicates are
        checked in registration order.

        Args:
            tp: The type to get the handler class for (an unparameterized type, or the origin of a parameterized type).

        Returns:
            The handler class, or `None` if no handler class matches the type.
        """
        try:
            handler_class = self._types.get(tp)
        except TypeError:
            # `tp` is unhashable:
            handler_class = None
        if handler_class is not None:
            return handler_class
        for predicate, handler_class in self._predicates:
            if predicate(tp):
                return handler_class
        return None


default_registry = TypeRegistry()
"""The registry holding the type handlers for the types supported by Pydantic."""
