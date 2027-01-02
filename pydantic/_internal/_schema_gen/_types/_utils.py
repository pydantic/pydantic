"""Utilities to set the constraints known by type handlers on core schemas."""

from __future__ import annotations

from typing import Any

import annotated_types as at
from pydantic_core import CoreSchema

from pydantic._internal import _constraints as c
from pydantic._internal._schema_gen._annotations_handler import AnnotationsHandler
from pydantic.types import AllowInfNan, FailFast, Strict

INEQUALITY_CONSTRAINTS = frozenset({at.Gt, at.Ge, at.Lt, at.Le})
NUMERIC_CONSTRAINTS = INEQUALITY_CONSTRAINTS | {at.MultipleOf}
LENGTH_CONSTRAINTS = frozenset({at.MinLen, at.MaxLen})


# Note: as of today, the attribute names on the constraint classes match the core schema field names exactly.
# if this differs at some point, this logic can be tweaked to handle the attribute name -> core schema field name conversion.
CONSTRAINT_KEYS: dict[type[Any], str] = {
    at.Gt: 'gt',
    at.Ge: 'ge',
    at.Lt: 'lt',
    at.Le: 'le',
    at.MultipleOf: 'multiple_of',
    at.MinLen: 'min_length',
    at.MaxLen: 'max_length',
    Strict: 'strict',
    AllowInfNan: 'allow_inf_nan',
    FailFast: 'fail_fast',
    c.Pattern: 'pattern',
    c.StripWhitespace: 'strip_whitespace',
    c.ToLower: 'to_lower',
    c.ToUpper: 'to_upper',
    c.AsciiOnly: 'ascii_only',
    c.CoerceNumbersToStr: 'coerce_numbers_to_str',
    c.MaxDigits: 'max_digits',
    c.DecimalPlaces: 'decimal_places',
}
"""A mapping between the constraint metadata classes and the name of their constraint."""


def apply_constraints(schema: CoreSchema, annotations_handler: AnnotationsHandler) -> CoreSchema:
    """Set the constraints known by the type handler on the core schema.

    Args:
        schema: The core schema to update.
        annotations_handler: The annotations handler holding the known constraints.

    Returns:
        The updated core schema.
    """
    known = annotations_handler._known
    if known is None:
        known = annotations_handler.iter_annotations()
    for annotation in known:
        key = CONSTRAINT_KEYS[type(annotation)]
        value = getattr(annotation, key)
        # Note: in theory, the value can't be None on annotation classes. We check it still for backwards compatibility:
        if value is not None:
            schema[key] = value  # pyright: ignore[reportGeneralTypeIssues]
    return schema
