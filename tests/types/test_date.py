import json
from datetime import date, datetime
from decimal import Decimal
from typing import Annotated

import pytest

from pydantic import Field, TypeAdapter, ValidationError


@pytest.mark.parametrize(
    'value,expected',
    [
        (date(2017, 5, 5), date(2017, 5, 5)),
        (datetime(2017, 5, 5), date(2017, 5, 5)),
        pytest.param('2017-05-05', date(2017, 5, 5), id='2017-05-05_str'),
        pytest.param(b'2017-05-05', date(2017, 5, 5), id='2017-05-05_bytes'),
        (1493942400000, date(2017, 5, 5)),
        (1493942400, date(2017, 5, 5)),
        (1493942400000.0, date(2017, 5, 5)),
        (Decimal(1493942400000), date(2017, 5, 5)),
        (datetime(2017, 5, 5, 10), ValidationError),
        pytest.param('2017-5-5', ValidationError, id='2017-5-5_str'),
        pytest.param(b'2017-5-5', ValidationError, id='2017-5-5_bytes'),
        (1493942401000, ValidationError),
        (1493942401000.0, ValidationError),
        (Decimal(1493942401000), ValidationError),
    ],
)
def test_date_validation(value, expected):
    ta = TypeAdapter(date)

    if expected is ValidationError:
        with pytest.raises(ValidationError):
            ta.validate_python(value)
    else:
        assert ta.validate_python(value) == expected


@pytest.mark.parametrize(
    'value,expected',
    [
        ('2024-01-01T00:00:00+01:00', None),
        ('2023-12-31T23:00:00Z', None),
        ('2023-12-31T19:00:00-05:00', date(2024, 1, 1)),
        ('2024-01-01T00:00:00Z', date(2024, 1, 1)),
        ('2024-01-01T01:00:00.000001+01:00', None),
        ('2700-01-01T01:00:00+01:00', date(2700, 1, 1)),
        ('9999-12-31T23:00:00-01:00', None),
    ],
)
def test_date_from_aware_datetime_uses_utc(value: str, expected: date | None) -> None:
    """https://github.com/pydantic/pydantic/issues/14323"""
    adapter = TypeAdapter(date)
    inputs = (
        (adapter.validate_python, value),
        (adapter.validate_python, datetime.fromisoformat(value)),
        (adapter.validate_json, json.dumps(value)),
    )
    for validate, input_value in inputs:
        if expected is None:
            with pytest.raises(
                ValidationError, check=lambda err: err.errors()[0]['type'] == 'date_from_datetime_inexact'
            ):
                validate(input_value)
        else:
            assert validate(input_value) == expected


def test_date_parsing_error():
    ta = TypeAdapter(date)

    with pytest.raises(ValidationError) as exc_info:
        ta.validate_python('XX1494012000')
    # insert_assert(exc_info.value.errors(include_url=False))
    assert exc_info.value.errors(include_url=False) == [
        {
            'type': 'date_from_datetime_parsing',
            'loc': (),
            'msg': 'Input should be a valid date or datetime, invalid character in year',
            'input': 'XX1494012000',
            'ctx': {'error': 'invalid character in year'},
        }
    ]


def test_strict_date():
    ta = TypeAdapter(Annotated[date, Field(strict=True)])

    assert ta.validate_python(date(2017, 5, 5)) == date(2017, 5, 5)

    with pytest.raises(ValidationError) as exc_info:
        ta.validate_python(datetime(2017, 5, 5))
    assert exc_info.value.errors(include_url=False) == [
        {
            'type': 'date_type',
            'loc': (),
            'msg': 'Input should be a valid date',
            'input': datetime(2017, 5, 5),
        }
    ]

    with pytest.raises(ValidationError) as exc_info:
        ta.validate_python('2017-05-05')
    assert exc_info.value.errors(include_url=False) == [
        {
            'type': 'date_type',
            'loc': (),
            'msg': 'Input should be a valid date',
            'input': '2017-05-05',
        }
    ]
