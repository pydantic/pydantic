from datetime import UTC, date, datetime, timedelta, timezone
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
    'value',
    [
        '2024-01-01T00:00:00Z',
        '2024-01-01T00:00:00+00:00',
        datetime(2024, 1, 1, tzinfo=UTC),
        datetime(2024, 1, 1, tzinfo=timezone(timedelta(0))),
    ],
)
def test_date_from_datetime_zero_offset(value: object) -> None:
    ta = TypeAdapter(date)

    assert ta.validate_python(value) == date(2024, 1, 1)
    if isinstance(value, str):
        assert ta.validate_json(f'"{value}"') == date(2024, 1, 1)


@pytest.mark.parametrize(
    'value',
    [
        '2024-01-01T00:00:00+01:00',
        '2024-01-01T00:00:00-05:00',
        datetime(2024, 1, 1, tzinfo=timezone(timedelta(hours=1))),
        datetime(2024, 1, 1, tzinfo=timezone(timedelta(hours=-5))),
    ],
)
def test_date_from_datetime_nonzero_offset(value: object) -> None:
    """https://github.com/pydantic/pydantic/issues/14323"""

    ta = TypeAdapter(date)

    with pytest.raises(ValidationError) as exc_info:
        ta.validate_python(value)

    assert exc_info.value.errors(include_url=False) == [
        {
            'type': 'date_from_datetime_offset',
            'loc': (),
            'msg': 'Datetimes provided to dates should be naive or have a zero UTC offset',
            'input': value,
        }
    ]

    if isinstance(value, str):
        with pytest.raises(ValidationError, match='type=date_from_datetime_offset'):
            ta.validate_json(f'"{value}"')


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
