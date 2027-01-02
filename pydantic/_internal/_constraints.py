"""Metadata classes for the constraints not publicly exposed standalone.

Other constraints are defined publicly in `annotated_types` (e.g. `Gt`) or `pydantic.types` (e.g. `Strict`).
"""

from __future__ import annotations

import dataclasses
from re import Pattern as RePattern
from typing import Literal

from ._fields import PydanticMetadata


@dataclasses.dataclass(frozen=True)
class Pattern(PydanticMetadata):
    """The string should match the regular expression."""

    pattern: str | RePattern[str]


@dataclasses.dataclass(frozen=True)
class StripWhitespace(PydanticMetadata):
    """Whether to strip leading and trailing whitespace from the string."""

    strip_whitespace: bool


@dataclasses.dataclass(frozen=True)
class ToLower(PydanticMetadata):
    """Whether to convert the string to lowercase."""

    to_lower: bool


@dataclasses.dataclass(frozen=True)
class ToUpper(PydanticMetadata):
    """Whether to convert the string to uppercase."""

    to_upper: bool


@dataclasses.dataclass(frozen=True)
class AsciiOnly(PydanticMetadata):
    """Whether the string should only contain ASCII characters."""

    ascii_only: bool


@dataclasses.dataclass(frozen=True)
class CoerceNumbersToStr(PydanticMetadata):
    """Whether to coerce numbers to strings."""

    coerce_numbers_to_str: bool


@dataclasses.dataclass(frozen=True)
class MaxDigits(PydanticMetadata):
    """The maximum number of digits of a decimal."""

    max_digits: int


@dataclasses.dataclass(frozen=True)
class DecimalPlaces(PydanticMetadata):
    """The maximum number of decimal places of a decimal."""

    decimal_places: int


@dataclasses.dataclass(frozen=True)
class UnionMode(PydanticMetadata):
    """The validation mode of a union."""

    union_mode: Literal['smart', 'left_to_right']
