import pytest

from pydantic.alias_generators import to_snake


@pytest.mark.parametrize(
    'value,expected',
    [
        ('v2beta', 'v_2_beta'),
        ('iso8601', 'iso_8601'),
        ('2d', '2_d'),
        ('foo123bar', 'foo_123_bar'),
        ('FOO123BAR', 'foo123_bar'),
        ('a1b2c3', 'a_1_b_2_c_3'),
    ],
)
def test_to_snake_digit_lowercase_boundary(value: str, expected: str) -> None:
    """https://github.com/pydantic/pydantic/issues/14456"""
    assert to_snake(value) == expected
