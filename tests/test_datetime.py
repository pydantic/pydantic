import json
import re
from datetime import UTC, date, datetime, time, timedelta, timezone
from typing import Annotated, Any

import pytest
from dirty_equals import HasRepr
from pydantic_core import to_jsonable_python

from pydantic import (
    AwareDatetime,
    BaseModel,
    ConfigDict,
    Field,
    FutureDate,
    FutureDatetime,
    NaiveDatetime,
    PastDate,
    PastDatetime,
    PydanticUserError,
    TypeAdapter,
    ValidationError,
    condate,
)

from .conftest import Err


def create_tz(minutes):
    return timezone(timedelta(minutes=minutes))


@pytest.fixture(scope='module', params=[FutureDate, Annotated[date, FutureDate()]])
def future_date_type(request):
    return request.param


@pytest.fixture(scope='module', params=[PastDate, Annotated[date, PastDate()]])
def past_date_type(request):
    return request.param


@pytest.fixture(scope='module', params=[FutureDatetime, Annotated[datetime, FutureDatetime()]])
def future_datetime_type(request):
    return request.param


@pytest.fixture(scope='module', params=[PastDatetime, Annotated[datetime, PastDatetime()]])
def past_datetime_type(request):
    return request.param


@pytest.fixture(scope='module', params=[AwareDatetime, Annotated[datetime, AwareDatetime()]])
def aware_datetime_type(request):
    return request.param


@pytest.fixture(scope='module', params=[NaiveDatetime, Annotated[datetime, NaiveDatetime()]])
def naive_datetime_type(request):
    return request.param


@pytest.fixture(scope='module', name='DateModel')
def date_model_fixture():
    class DateModel(BaseModel):
        d: date

    return DateModel


@pytest.mark.parametrize(
    'value,result',
    [
        # Valid inputs
        (1_493_942_400, date(2017, 5, 5)),
        (1_493_942_400_000, date(2017, 5, 5)),
        (0, date(1970, 1, 1)),
        ('2012-04-23', date(2012, 4, 23)),
        (b'2012-04-23', date(2012, 4, 23)),
        (date(2012, 4, 9), date(2012, 4, 9)),
        (datetime(2012, 4, 9, 0, 0), date(2012, 4, 9)),
        # Invalid inputs
        (datetime(2012, 4, 9, 12, 15), Err('Datetimes provided to dates should have zero time - e.g. be exact dates')),
        ('x20120423', Err('Input should be a valid date or datetime, input is too short')),
        ('2012-04-56', Err('Input should be a valid date or datetime, day value is outside expected range')),
        (19_999_958_400, date(2603, 10, 11)),  # just before watershed
        (20000044800, Err('type=date_from_datetime_inexact,')),  # just after watershed
        (1_549_238_400, date(2019, 2, 4)),  # nowish in s
        (1_549_238_400_000, date(2019, 2, 4)),  # nowish in ms
        (1_549_238_400_000_000, Err('Input should be a valid date or datetime, dates after 9999')),  # nowish in μs
        (1_549_238_400_000_000_000, Err('Input should be a valid date or datetime, dates after 9999')),  # nowish in ns
        ('infinity', Err('Input should be a valid date or datetime, input is too short')),
        (float('inf'), Err('Input should be a valid date or datetime, dates after 9999')),
        (int('1' + '0' * 100), Err('Input should be a valid date or datetime, dates after 9999')),
        (1e1000, Err('Input should be a valid date or datetime, dates after 9999')),
        (float('-infinity'), Err('Input should be a valid date or datetime, dates before 0000')),
        (float('nan'), Err('Input should be a valid date or datetime, NaN values not permitted')),
    ],
)
def test_date_parsing(DateModel, value, result):
    if isinstance(result, Err):
        with pytest.raises(ValidationError, match=result.message_escaped()):
            DateModel(d=value)
    else:
        assert DateModel(d=value).d == result


@pytest.fixture(scope='module', name='TimeModel')
def time_model_fixture():
    class TimeModel(BaseModel):
        d: time

    return TimeModel


@pytest.mark.parametrize(
    'value,result',
    [
        # Valid inputs
        ('09:15:00', time(9, 15)),
        ('10:10', time(10, 10)),
        ('10:20:30.400', time(10, 20, 30, 400_000)),
        (b'10:20:30.400', time(10, 20, 30, 400_000)),
        (time(4, 8, 16), time(4, 8, 16)),
        (3610, time(1, 0, 10)),
        (3600.5, time(1, 0, 0, 500000)),
        (86400 - 1, time(23, 59, 59)),
        # Invalid inputs
        ('4:8:16', Err('Input should be in a valid time format, invalid character in hour [type=time_parsing,')),
        (86400, Err('Input should be in a valid time format, numeric times may not exceed 86,399 seconds')),
        ('xxx', Err('Input should be in a valid time format, input is too short [type=time_parsing,')),
        ('091500', Err('Input should be in a valid time format, invalid time separator, expected `:`')),
        (b'091500', Err('Input should be in a valid time format, invalid time separator, expected `:`')),
        ('09:15:90', Err('Input should be in a valid time format, second value is outside expected range of 0-59')),
        ('11:05:00Y', Err('Input should be in a valid time format, invalid timezone sign')),
        # https://github.com/pydantic/speedate/issues/10
        ('11:05:00-05:30', time(11, 5, 0, tzinfo=create_tz(-330))),
        ('11:05:00-0530', time(11, 5, 0, tzinfo=create_tz(-330))),
        ('11:05:00Z', time(11, 5, 0, tzinfo=UTC)),
        ('11:05:00+00:00', time(11, 5, 0, tzinfo=UTC)),
        ('11:05-06:00', time(11, 5, 0, tzinfo=create_tz(-360))),
        ('11:05+06:00', time(11, 5, 0, tzinfo=create_tz(360))),
        ('11:05:00-25:00', Err('Input should be in a valid time format, timezone offset must be less than 24 hours')),
    ],
)
def test_time_parsing(TimeModel, value, result):
    if isinstance(result, Err):
        with pytest.raises(ValidationError, match=result.message_escaped()):
            TimeModel(d=value)
    else:
        assert TimeModel(d=value).d == result


@pytest.fixture(scope='module', name='DatetimeModel')
def datetime_model_fixture():
    class DatetimeModel(BaseModel):
        dt: datetime

    return DatetimeModel


@pytest.mark.parametrize(
    'value,result',
    [
        # Valid inputs
        # values in seconds
        (1_494_012_444.883_309, datetime(2017, 5, 5, 19, 27, 24, 883_309, tzinfo=UTC)),
        (1_494_012_444, datetime(2017, 5, 5, 19, 27, 24, tzinfo=UTC)),
        # values in ms
        (1_494_012_444_000, datetime(2017, 5, 5, 19, 27, 24, tzinfo=UTC)),
        ('2012-04-23T09:15:00', datetime(2012, 4, 23, 9, 15)),
        ('2012-04-23T09:15:00Z', datetime(2012, 4, 23, 9, 15, 0, 0, UTC)),
        ('2012-04-23T10:20:30.400+02:30', datetime(2012, 4, 23, 10, 20, 30, 400_000, create_tz(150))),
        ('2012-04-23T10:20:30.400+02:00', datetime(2012, 4, 23, 10, 20, 30, 400_000, create_tz(120))),
        ('2012-04-23T10:20:30.400-02:00', datetime(2012, 4, 23, 10, 20, 30, 400_000, create_tz(-120))),
        (b'2012-04-23T10:20:30.400-02:00', datetime(2012, 4, 23, 10, 20, 30, 400_000, create_tz(-120))),
        (datetime(2017, 5, 5), datetime(2017, 5, 5)),
        (0, datetime(1970, 1, 1, 0, 0, 0, tzinfo=UTC)),
        # Numeric inputs as strings
        ('1494012444.883309', datetime(2017, 5, 5, 19, 27, 24, 883309, tzinfo=UTC)),
        ('1494012444', datetime(2017, 5, 5, 19, 27, 24, tzinfo=UTC)),
        (b'1494012444', datetime(2017, 5, 5, 19, 27, 24, tzinfo=UTC)),
        ('1494012444000.883309', datetime(2017, 5, 5, 19, 27, 24, 883, tzinfo=UTC)),
        ('-1494012444000.883309', datetime(1922, 8, 29, 4, 32, 35, 999117, tzinfo=UTC)),
        (19_999_999_999, datetime(2603, 10, 11, 11, 33, 19, tzinfo=UTC)),  # just before watershed
        (20_000_000_001, datetime(1970, 8, 20, 11, 33, 20, 1000, tzinfo=UTC)),  # just after watershed
        (1_549_316_052, datetime(2019, 2, 4, 21, 34, 12, 0, tzinfo=UTC)),  # nowish in s
        (1_549_316_052_104, datetime(2019, 2, 4, 21, 34, 12, 104_000, tzinfo=UTC)),  # nowish in ms
        # Invalid inputs
        (1_549_316_052_104_324, Err('Input should be a valid datetime, dates after 9999')),  # nowish in μs
        (1_549_316_052_104_324_096, Err('Input should be a valid datetime, dates after 9999')),  # nowish in ns
        (float('inf'), Err('Input should be a valid datetime, dates after 9999')),
        (float('-inf'), Err('Input should be a valid datetime, dates before 0000')),
        (1e50, Err('Input should be a valid datetime, dates after 9999')),
        (float('nan'), Err('Input should be a valid datetime, NaN values not permitted')),
    ],
)
def test_datetime_parsing(DatetimeModel, value, result):
    if isinstance(result, Err):
        with pytest.raises(ValidationError, match=result.message_escaped()):
            DatetimeModel(dt=value)
    else:
        assert DatetimeModel(dt=value).dt == result


@pytest.mark.parametrize(
    'val_temporal_unit, input_value, expected',
    [
        # 'seconds' mode: treat as seconds since epoch
        ('seconds', 1654646400, datetime(2022, 6, 8, tzinfo=UTC)),
        ('seconds', '1654646400', datetime(2022, 6, 8, tzinfo=UTC)),
        ('seconds', 1654646400.123456, datetime(2022, 6, 8, 0, 0, 0, 123456, tzinfo=UTC)),
        ('seconds', 8640000000.0, datetime(2243, 10, 17, tzinfo=UTC)),
        ('seconds', 92534400000.0, datetime(4902, 4, 20, tzinfo=UTC)),
        # 'milliseconds' mode: treat as milliseconds since epoch
        ('milliseconds', 1654646400, datetime(1970, 1, 20, 3, 37, 26, 400000, tzinfo=UTC)),
        ('milliseconds', 1654646400123, datetime(2022, 6, 8, 0, 0, 0, 123000, tzinfo=UTC)),
        ('milliseconds', '1654646400123', datetime(2022, 6, 8, 0, 0, 0, 123000, tzinfo=UTC)),
        ('milliseconds', 8640000000.0, datetime(1970, 4, 11, tzinfo=UTC)),
        ('milliseconds', 92534400000.0, datetime(1972, 12, 7, tzinfo=UTC)),
        (
            'milliseconds',
            1654646400123.456,
            datetime(2022, 6, 8, 0, 0, 0, 123456, tzinfo=UTC),
        ),
        # 'infer' mode: large numbers are ms, small are s
        ('infer', 1654646400, datetime(2022, 6, 8, tzinfo=UTC)),
        ('infer', 1654646400123, datetime(2022, 6, 8, 0, 0, 0, 123000, tzinfo=UTC)),
        (
            'infer',
            1654646400123.456,
            datetime(2022, 6, 8, 0, 0, 0, 123456, tzinfo=UTC),
        ),
        ('infer', 8640000000.0, datetime(2243, 10, 17, tzinfo=UTC)),
        ('infer', 92534400000.0, datetime(1972, 12, 7, tzinfo=UTC)),
    ],
)
def test_val_temporal_unit_datetime(val_temporal_unit, input_value, expected):
    class DatetimeModel(BaseModel):
        dt: datetime

        model_config = {
            'val_temporal_unit': val_temporal_unit,
        }

    assert DatetimeModel(dt=input_value).dt == expected


@pytest.mark.parametrize(
    'val_temporal_unit, input_value, expected',
    [
        # 'seconds' mode: treat as seconds since epoch
        ('seconds', 1654646400, date(2022, 6, 8)),
        ('seconds', '1654646400', date(2022, 6, 8)),
        ('seconds', 1654646400.0, date(2022, 6, 8)),
        ('seconds', 8640000000.0, date(2243, 10, 17)),
        ('seconds', 92534400000.0, date(4902, 4, 20)),
        # 'milliseconds' mode: treat as milliseconds since epoch
        ('milliseconds', 1654646400000, date(2022, 6, 8)),
        ('milliseconds', '1654646400000', date(2022, 6, 8)),
        ('milliseconds', 1654646400000.0, date(2022, 6, 8)),
        ('milliseconds', 8640000000.0, date(1970, 4, 11)),
        ('milliseconds', 92534400000.0, date(1972, 12, 7)),
        # 'infer' mode: large numbers are ms, small are s
        ('infer', 1654646400, date(2022, 6, 8)),
        ('infer', 1654646400000, date(2022, 6, 8)),
        ('infer', 8640000000.0, date(2243, 10, 17)),
        ('infer', 92534400000.0, date(1972, 12, 7)),
    ],
)
def test_val_temporal_unit_date(val_temporal_unit, input_value, expected):
    class DateModel(BaseModel):
        dt: date

        model_config = {
            'val_temporal_unit': val_temporal_unit,
        }

    assert DateModel(dt=input_value).dt == expected


@pytest.mark.parametrize(
    'value,result',
    [
        # Invalid inputs
        ('2012-4-9 4:8:16', Err('Input should be a valid datetime or date, invalid character in month')),
        ('x20120423091500', Err('Input should be a valid datetime or date, invalid character in year')),
        ('2012-04-56T09:15:90', Err('Input should be a valid datetime or date, day value is outside expected range')),
        (
            '2012-04-23T11:05:00-25:00',
            Err('Input should be a valid datetime or date, unexpected extra characters at the end of the input'),
        ),
        ('infinity', Err('Input should be a valid datetime or date, input is too short')),
    ],
)
def test_datetime_parsing_from_str(DatetimeModel, value, result):
    if isinstance(result, Err):
        with pytest.raises(ValidationError, match=result.message_escaped()):
            DatetimeModel(dt=value)
    else:
        assert DatetimeModel(dt=value).dt == result


def test_aware_datetime_validation_success(aware_datetime_type):
    class Model(BaseModel):
        foo: aware_datetime_type

    value = datetime.now(tz=UTC)

    assert Model(foo=value).foo == value


def test_aware_datetime_validation_fails(aware_datetime_type):
    class Model(BaseModel):
        foo: aware_datetime_type

    value = datetime.now()

    with pytest.raises(ValidationError) as exc_info:
        Model(foo=value)

    assert exc_info.value.errors(include_url=False) == [
        {
            'type': 'timezone_aware',
            'loc': ('foo',),
            'msg': 'Input should have timezone info',
            'input': value,
        }
    ]


def test_naive_datetime_validation_success(naive_datetime_type):
    class Model(BaseModel):
        foo: naive_datetime_type

    value = datetime.now()

    assert Model(foo=value).foo == value


def test_naive_datetime_validation_fails(naive_datetime_type):
    class Model(BaseModel):
        foo: naive_datetime_type

    value = datetime.now(tz=UTC)

    with pytest.raises(ValidationError) as exc_info:
        Model(foo=value)

    assert exc_info.value.errors(include_url=False) == [
        {
            'type': 'timezone_naive',
            'loc': ('foo',),
            'msg': 'Input should not have timezone info',
            'input': value,
        }
    ]


@pytest.fixture(scope='module', name='timedelta_ta')
def timedelta_ta_fixture() -> TypeAdapter[timedelta]:
    return TypeAdapter(timedelta)


@pytest.mark.parametrize(
    'delta',
    [
        timedelta(days=4, minutes=15, seconds=30, milliseconds=100),  # fractions of seconds
        timedelta(hours=10, minutes=15, seconds=30),  # hours, minutes, seconds
        timedelta(days=4, minutes=15, seconds=30),  # multiple days
        timedelta(days=1, minutes=00, seconds=00),  # single day
        timedelta(days=-4, minutes=15, seconds=30),  # negative durations
        timedelta(minutes=15, seconds=30),  # minute & seconds
        timedelta(seconds=30),  # seconds
    ],
)
def test_parse_python_format(timedelta_ta: TypeAdapter[timedelta], delta):
    assert timedelta_ta.validate_python(delta) == delta
    # assert timedelta_ta.validate_python(str(delta)) == delta


@pytest.mark.parametrize(
    'value,result',
    [
        # seconds
        (timedelta(seconds=30), timedelta(seconds=30)),
        (30, timedelta(seconds=30)),
        (30.1, timedelta(seconds=30, milliseconds=100)),
        (9.9e-05, timedelta(microseconds=99)),
        # minutes seconds
        ('00:15:30', timedelta(minutes=15, seconds=30)),
        ('00:05:30', timedelta(minutes=5, seconds=30)),
        # hours minutes seconds
        ('10:15:30', timedelta(hours=10, minutes=15, seconds=30)),
        ('01:15:30', timedelta(hours=1, minutes=15, seconds=30)),
        # ('100:200:300', timedelta(hours=100, minutes=200, seconds=300)),
        # days
        ('4d,00:15:30', timedelta(days=4, minutes=15, seconds=30)),
        ('4d,10:15:30', timedelta(days=4, hours=10, minutes=15, seconds=30)),
        # fractions of seconds
        ('00:15:30.1', timedelta(minutes=15, seconds=30, milliseconds=100)),
        ('00:15:30.01', timedelta(minutes=15, seconds=30, milliseconds=10)),
        ('00:15:30.001', timedelta(minutes=15, seconds=30, milliseconds=1)),
        ('00:15:30.0001', timedelta(minutes=15, seconds=30, microseconds=100)),
        ('00:15:30.00001', timedelta(minutes=15, seconds=30, microseconds=10)),
        ('00:15:30.000001', timedelta(minutes=15, seconds=30, microseconds=1)),
        (b'00:15:30.000001', timedelta(minutes=15, seconds=30, microseconds=1)),
        # negative
        ('-4d,00:15:30', timedelta(days=-4, minutes=-15, seconds=-30)),
        (-172800, timedelta(days=-2)),
        ('-00:15:30', timedelta(minutes=-15, seconds=-30)),
        ('-01:15:30', timedelta(hours=-1, minutes=-15, seconds=-30)),
        (-30.1, timedelta(seconds=-30, milliseconds=-100)),
        # iso_8601
        ('30', Err('Input should be a valid timedelta, "day" identifier')),
        ('P4Y', timedelta(days=1460)),
        ('P4M', timedelta(days=120)),
        ('P4W', timedelta(days=28)),
        ('P4D', timedelta(days=4)),
        ('P0.5D', timedelta(hours=12)),
        ('PT5H', timedelta(hours=5)),
        ('PT5M', timedelta(minutes=5)),
        ('PT5S', timedelta(seconds=5)),
        ('PT0.000005S', timedelta(microseconds=5)),
        (b'PT0.000005S', timedelta(microseconds=5)),
    ],
)
def test_parse_durations(timedelta_ta: TypeAdapter[timedelta], value, result):
    if isinstance(result, Err):
        with pytest.raises(ValidationError, match=result.message_escaped()):
            timedelta_ta.validate_python(value)
    else:
        assert timedelta_ta.validate_python(value) == result


@pytest.mark.parametrize(
    'value',
    [
        999_999_999 * 86400 + 86400,
        86400 * 2**32,
        86400 * (2**32 + 5),
        -86400 * (2**32 + 5),
    ],
)
def test_parse_durations_large_int(timedelta_ta: TypeAdapter[timedelta], value: int) -> None:
    """https://github.com/pydantic/pydantic/issues/13969"""

    assert timedelta_ta.validate_python(999_999_999 * 86400) == timedelta(days=999_999_999)

    with pytest.raises(ValidationError, match='durations may not exceed 999,999,999 days'):
        timedelta_ta.validate_python(value)
    with pytest.raises(ValidationError, match='durations may not exceed 999,999,999 days'):
        timedelta_ta.validate_json(str(value))


@pytest.mark.parametrize(
    'field, value, error_message',
    [
        ('dt', [], 'Input should be a valid datetime'),
        ('dt', {}, 'Input should be a valid datetime'),
        ('dt', object, 'Input should be a valid datetime'),
        ('d', [], 'Input should be a valid date'),
        ('d', {}, 'Input should be a valid date'),
        ('d', object, 'Input should be a valid date'),
        ('t', [], 'Input should be a valid time'),
        ('t', {}, 'Input should be a valid time'),
        ('t', object, 'Input should be a valid time'),
        ('td', [], 'Input should be a valid timedelta'),
        ('td', {}, 'Input should be a valid timedelta'),
        ('td', object, 'Input should be a valid timedelta'),
    ],
)
def test_model_type_errors(field, value, error_message):
    class Model(BaseModel):
        dt: datetime | None = None
        d: date | None = None
        t: time | None = None
        td: timedelta | None = None

    with pytest.raises(ValidationError) as exc_info:
        Model(**{field: value})
    assert len(exc_info.value.errors(include_url=False)) == 1
    error = exc_info.value.errors(include_url=False)[0]
    assert error['msg'] == error_message


@pytest.mark.parametrize('field', ['dt', 'd', 't'])
def test_unicode_decode_error(field):
    class Model(BaseModel):
        dt: datetime | None = None
        d: date | None = None
        t: time | None = None
        td: timedelta | None = None

    with pytest.raises(ValidationError) as exc_info:
        Model(**{field: b'\x81\x81\x81\x81\x81\x81\x81\x81'})
    assert exc_info.value.error_count() == 1
    # errors vary


def test_nan():
    class Model(BaseModel):
        dt: datetime
        d: date

    with pytest.raises(ValidationError) as exc_info:
        Model(dt=float('nan'), d=float('nan'))
    # insert_assert(exc_info.value.errors(include_url=False))
    assert exc_info.value.errors(include_url=False) == [
        {
            'type': 'datetime_parsing',
            'loc': ('dt',),
            'msg': 'Input should be a valid datetime, NaN values not permitted',
            'input': HasRepr('nan'),
            'ctx': {'error': 'NaN values not permitted'},
        },
        {
            'type': 'date_from_datetime_parsing',
            'loc': ('d',),
            'msg': 'Input should be a valid date or datetime, NaN values not permitted',
            'input': HasRepr('nan'),
            'ctx': {'error': 'NaN values not permitted'},
        },
    ]


@pytest.mark.parametrize(
    'constraint,msg,ok_value,error_value',
    [
        ('gt', 'greater than', date(2020, 1, 2), date(2019, 12, 31)),
        ('gt', 'greater than', date(2020, 1, 2), date(2020, 1, 1)),
        ('ge', 'greater than or equal to', date(2020, 1, 2), date(2019, 12, 31)),
        ('ge', 'greater than or equal to', date(2020, 1, 1), date(2019, 12, 31)),
        ('lt', 'less than', date(2019, 12, 31), date(2020, 1, 2)),
        ('lt', 'less than', date(2019, 12, 31), date(2020, 1, 1)),
        ('le', 'less than or equal to', date(2019, 12, 31), date(2020, 1, 2)),
        ('le', 'less than or equal to', date(2020, 1, 1), date(2020, 1, 2)),
    ],
)
def test_date_constraints(constraint, msg, ok_value, error_value):
    class Model(BaseModel):
        a: condate(**{constraint: date(2020, 1, 1)})

    assert Model(a=ok_value).model_dump() == {'a': ok_value}

    with pytest.raises(ValidationError, match=re.escape(f'Input should be {msg} 2020-01-01')):
        Model(a=error_value)


@pytest.mark.parametrize(
    'value,result',
    (
        ('1996-01-22', date(1996, 1, 22)),
        (date(1996, 1, 22), date(1996, 1, 22)),
    ),
)
def test_past_date_validation_success(value, result, past_date_type):
    class Model(BaseModel):
        foo: past_date_type

    assert Model(foo=value).foo == result


@pytest.mark.parametrize(
    'value_fn',
    (
        pytest.param(lambda: date.today(), id='today'),
        pytest.param(lambda: date.today() + timedelta(1), id='tomorrow'),
        pytest.param(lambda: '2064-06-01', id='future-str'),
    ),
)
def test_past_date_validation_fails(value_fn, past_date_type):
    value = value_fn()

    class Model(BaseModel):
        foo: past_date_type

    with pytest.raises(ValidationError) as exc_info:
        Model(foo=value)
    # insert_assert(exc_info.value.errors(include_url=False))
    assert exc_info.value.errors(include_url=False) == [
        {
            'type': 'date_past',
            'loc': ('foo',),
            'msg': 'Date should be in the past',
            'input': value,
        }
    ]


@pytest.mark.parametrize(
    'value_fn',
    (
        pytest.param(lambda: (date.today() + timedelta(1), date.today() + timedelta(1)), id='tomorrow'),
        pytest.param(lambda: ('2064-06-01', date(2064, 6, 1)), id='future-str'),
    ),
)
def test_future_date_validation_success(value_fn, future_date_type):
    value, result = value_fn()

    class Model(BaseModel):
        foo: future_date_type

    assert Model(foo=value).foo == result


@pytest.mark.parametrize(
    'value_fn',
    (
        pytest.param(lambda: date.today(), id='today'),
        pytest.param(lambda: date.today() - timedelta(1), id='yesterday'),
        pytest.param(lambda: '1996-01-22', id='past-str'),
    ),
)
def test_future_date_validation_fails(value_fn, future_date_type):
    value = value_fn()

    class Model(BaseModel):
        foo: future_date_type

    with pytest.raises(ValidationError) as exc_info:
        Model(foo=value)
    # insert_assert(exc_info.value.errors(include_url=False))
    assert exc_info.value.errors(include_url=False) == [
        {
            'type': 'date_future',
            'loc': ('foo',),
            'msg': 'Date should be in the future',
            'input': value,
        }
    ]


@pytest.mark.parametrize(
    'value,result',
    (
        ('1996-01-22T10:20:30', datetime(1996, 1, 22, 10, 20, 30)),
        (datetime(1996, 1, 22, 10, 20, 30), datetime(1996, 1, 22, 10, 20, 30)),
    ),
)
def test_past_datetime_validation_success(value, result, past_datetime_type):
    class Model(BaseModel):
        foo: past_datetime_type

    assert Model(foo=value).foo == result


@pytest.mark.parametrize(
    'value',
    (
        datetime.now() + timedelta(1),
        '2064-06-01T10:20:30',
    ),
)
def test_past_datetime_validation_fails(value, past_datetime_type):
    class Model(BaseModel):
        foo: past_datetime_type

    with pytest.raises(ValidationError) as exc_info:
        Model(foo=value)
    assert exc_info.value.errors(include_url=False) == [
        {
            'type': 'datetime_past',
            'loc': ('foo',),
            'msg': 'Input should be in the past',
            'input': value,
        }
    ]


def test_future_datetime_validation_success(future_datetime_type):
    class Model(BaseModel):
        foo: future_datetime_type

    d = datetime.now() + timedelta(1)
    assert Model(foo=d).foo == d
    assert Model(foo='2064-06-01T10:20:30').foo == datetime(2064, 6, 1, 10, 20, 30)


@pytest.mark.parametrize(
    'value',
    (
        datetime.now(),
        datetime.now() - timedelta(1),
        '1996-01-22T10:20:30',
    ),
)
def test_future_datetime_validation_fails(value, future_datetime_type):
    class Model(BaseModel):
        foo: future_datetime_type

    with pytest.raises(ValidationError) as exc_info:
        Model(foo=value)
    assert exc_info.value.errors(include_url=False) == [
        {
            'type': 'datetime_future',
            'loc': ('foo',),
            'msg': 'Input should be in the future',
            'input': value,
        }
    ]


@pytest.mark.parametrize(
    'annotation',
    (
        PastDate,
        PastDatetime,
        FutureDate,
        FutureDatetime,
        NaiveDatetime,
        AwareDatetime,
    ),
)
def test_invalid_annotated_type(annotation):
    with pytest.raises(PydanticUserError, match=f"'{annotation.__name__}' cannot annotate 'str'."):

        class Model(BaseModel):
            foo: Annotated[str, annotation()]


def test_tzinfo_could_be_reused():
    class Model(BaseModel):
        value: datetime

    m = Model(value='2015-10-21T15:28:00.000000+01:00')
    assert m.model_dump_json() == '{"value":"2015-10-21T15:28:00+01:00"}'

    target = datetime(1955, 11, 12, 14, 38, tzinfo=m.value.tzinfo)
    assert target == datetime(1955, 11, 12, 14, 38, tzinfo=timezone(timedelta(hours=1)))

    now = datetime.now(tz=m.value.tzinfo)
    assert isinstance(now, datetime)


def test_datetime_from_date_str():
    class Model(BaseModel):
        value: datetime

    m = Model(value='2015-10-21')
    assert m.value == datetime(2015, 10, 21, 0, 0)


@pytest.mark.parametrize(
    'dt,expected_to_json,mode',
    [
        (
            datetime(2024, 1, 1, 0, 0, 0),
            b'"2024-01-01T00:00:00"',
            'iso8601',
        ),
        (
            datetime(2024, 1, 1, 0, 0, 0),
            b'1704067200.0',
            'seconds',
        ),
        (
            datetime(2024, 1, 1, 0, 0, 0),
            b'1704067200000.0',
            'milliseconds',
        ),
        (
            datetime(2024, 1, 1, 1, 1, 1, 23),
            b'1704070861.000023',
            'seconds',
        ),
        (
            datetime(2024, 1, 1, 1, 1, 1, 23),
            b'1704070861000.023',
            'milliseconds',
        ),
    ],
)
def test_config_datetime(dt: datetime, expected_to_json, mode):
    ta = TypeAdapter(datetime, config={'ser_json_temporal': mode})

    instance = ta.validate_python(dt)

    assert instance == dt
    assert ta.dump_json(instance) == expected_to_json


@pytest.mark.parametrize(
    'dt,expected_to_json,mode',
    [
        (
            date(2024, 1, 1),
            b'"2024-01-01"',
            'iso8601',
        ),
        (
            date(2024, 1, 1),
            b'1704067200.0',
            'seconds',
        ),
        (
            date(2024, 1, 1),
            b'1704067200000.0',
            'milliseconds',
        ),
    ],
)
def test_config_date(dt: date, expected_to_json, mode):
    ta = TypeAdapter(date, config={'ser_json_temporal': mode})

    instance = ta.validate_python(dt)

    assert instance == dt
    assert ta.dump_json(instance) == expected_to_json


@pytest.mark.parametrize(
    't,expected_to_json,mode',
    [
        (
            time(3, 14, 1, 59263),
            b'"03:14:01.059263"',
            'iso8601',
        ),
        (
            time(3, 14, 1, 59263),
            b'11641.059263',
            'seconds',
        ),
        (
            time(3, 14, 1, 59263),
            b'11641059.263',
            'milliseconds',
        ),
    ],
)
def test_config_time(t: date, expected_to_json, mode):
    ta = TypeAdapter(time, config={'ser_json_temporal': mode})

    instance = ta.validate_python(t)

    assert instance == t
    assert ta.dump_json(instance) == expected_to_json


def test_ser_json_temporal_milliseconds_time_timedelta_round_trip() -> None:
    """https://github.com/pydantic/pydantic/issues/14612"""

    class Job(BaseModel):
        model_config = ConfigDict(ser_json_temporal='milliseconds', val_temporal_unit='milliseconds')
        duration: timedelta

    duration = timedelta(seconds=90)
    data = Job(duration=duration).model_dump_json()
    assert json.loads(data) == {'duration': 90000.0}
    assert Job.model_validate_json(data).duration == duration
    assert Job.model_validate(json.loads(data)).duration == duration

    class Slot(BaseModel):
        model_config = ConfigDict(ser_json_temporal='milliseconds', val_temporal_unit='milliseconds')
        starts_at: time

    starts_at = time(1, 2, 3)
    data = Slot(starts_at=starts_at).model_dump_json()
    assert json.loads(data) == {'starts_at': 3723000.0}
    assert Slot.model_validate_json(data).starts_at == starts_at
    assert Slot.model_validate(json.loads(data)).starts_at == starts_at

    # The numeric form has no timezone offset, so an aware time is read back as naive.
    aware = time(1, 2, 3, tzinfo=UTC)
    assert Slot.model_validate_json(Slot(starts_at=aware).model_dump_json()).starts_at == starts_at


@pytest.mark.parametrize('ser_json_temporal', ['seconds', 'milliseconds'])
@pytest.mark.parametrize(
    'duration, starts_at',
    [
        (timedelta(0), time(0)),
        (timedelta(seconds=90), time(1, 2, 3)),
        (timedelta(seconds=-90, microseconds=-250000), time(0, 0, 1, 500000)),
        (timedelta(days=2, milliseconds=250), time(23, 59, 59, 999000)),
        (timedelta(microseconds=1000), time(0, 0, 0, 1000)),
    ],
)
def test_temporal_numeric_round_trip_time_and_timedelta(ser_json_temporal, duration, starts_at) -> None:
    """https://github.com/pydantic/pydantic/issues/14612"""

    class Record(BaseModel):
        model_config = ConfigDict(ser_json_temporal=ser_json_temporal, val_temporal_unit=ser_json_temporal)
        when: datetime
        day: date
        starts_at: time
        duration: timedelta

    original = Record(
        when=datetime(2024, 1, 1, 1, 2, 3, tzinfo=UTC),
        day=date(2024, 1, 1),
        starts_at=starts_at,
        duration=duration,
    )
    payload = original.model_dump_json()
    assert Record.model_validate_json(payload) == original

    ta_time = TypeAdapter(
        time, config=ConfigDict(ser_json_temporal=ser_json_temporal, val_temporal_unit=ser_json_temporal)
    )
    assert ta_time.validate_json(ta_time.dump_json(starts_at)) == starts_at
    ta_delta = TypeAdapter(
        timedelta, config=ConfigDict(ser_json_temporal=ser_json_temporal, val_temporal_unit=ser_json_temporal)
    )
    assert ta_delta.validate_json(ta_delta.dump_json(duration)) == duration


def test_val_temporal_unit_milliseconds_time_timedelta_inputs() -> None:
    """https://github.com/pydantic/pydantic/issues/14612"""

    class Model(BaseModel):
        model_config = ConfigDict(val_temporal_unit='milliseconds')
        starts_at: time
        duration: timedelta

    assert Model(starts_at=3723000, duration=90000) == Model(starts_at=time(1, 2, 3), duration=timedelta(seconds=90))
    assert Model(starts_at=3723500.5, duration=-1500.5).starts_at == time(1, 2, 3, 500500)
    assert Model(starts_at=3723500.5, duration=-1500.5).duration == timedelta(seconds=-1, microseconds=-500500)
    # ISO strings and real instances are unchanged by the numeric unit.
    assert Model(starts_at='01:02:03', duration='PT1M30S') == Model(
        starts_at=time(1, 2, 3), duration=timedelta(seconds=90)
    )
    assert Model(starts_at=time(1, 2, 3, tzinfo=UTC), duration=timedelta(seconds=90)).starts_at == time(
        1, 2, 3, tzinfo=UTC
    )


def test_val_temporal_unit_infer_does_not_rescale_time_or_timedelta() -> None:
    """https://github.com/pydantic/pydantic/issues/14612"""

    class Model(BaseModel):
        model_config = ConfigDict(ser_json_temporal='milliseconds', val_temporal_unit='infer')
        starts_at: time
        duration: timedelta

    # 90_000 is below the datetime epoch cutoff, so `infer` still means seconds.
    assert Model(starts_at=90, duration=90000).duration == timedelta(days=1, seconds=3600)
    assert Model(starts_at=90, duration=90000).starts_at == time(0, 1, 30)

    data = Model(starts_at=time(1, 2, 3), duration=timedelta(seconds=90)).model_dump_json()
    with pytest.raises(ValidationError, match='numeric times may not exceed 86,399 seconds'):
        Model.model_validate_json(data)


def test_val_temporal_unit_milliseconds_constraints_and_strict() -> None:
    """https://github.com/pydantic/pydantic/issues/14612"""

    class Bounded(BaseModel):
        model_config = ConfigDict(val_temporal_unit='milliseconds')
        duration: Annotated[timedelta, Field(gt=timedelta(seconds=1))]
        starts_at: Annotated[time, Field(ge=time(1, 0))]

    assert Bounded(duration=1500, starts_at=3_600_000).duration == timedelta(seconds=1, microseconds=500_000)
    assert Bounded(duration=1500, starts_at=3_600_000).starts_at == time(1, 0)
    with pytest.raises(ValidationError, match='greater than 1 second'):
        Bounded(duration=1000, starts_at=3_600_000)
    with pytest.raises(ValidationError, match='greater than or equal to 01:00:00'):
        Bounded(duration=2000, starts_at=3_599_999)

    class StrictSlot(BaseModel):
        model_config = ConfigDict(val_temporal_unit='milliseconds', strict=True)
        starts_at: time

    with pytest.raises(ValidationError, match='valid time'):
        StrictSlot(starts_at=3723000)
    assert StrictSlot(starts_at=time(1, 2, 3)).starts_at == time(1, 2, 3)


TEMPORAL_VALUES = {
    'datetime': datetime(2024, 1, 1),
    'date': date(2024, 1, 1),
    'time': time(1),
    'timedelta': timedelta(seconds=1),
    datetime(2024, 1, 1): 'datetime_key',
    timedelta(seconds=1): 'timedelta_key',
}


@pytest.mark.parametrize(
    ['config', 'expected'],
    [
        (
            {'ser_json_timedelta': 'float'},
            {
                'datetime': '2024-01-01T00:00:00',
                'date': '2024-01-01',
                'time': '01:00:00',
                'timedelta': 1.0,
                '2024-01-01T00:00:00': 'datetime_key',
                '1': 'timedelta_key',
            },
        ),
        (
            {'ser_json_temporal': 'milliseconds', 'ser_json_timedelta': 'float'},
            {
                'datetime': 1704067200000.0,
                'date': 1704067200000.0,
                'time': 3600000.0,
                'timedelta': 1000.0,
                '1704067200000': 'datetime_key',
                '1000': 'timedelta_key',
            },
        ),
    ],
)
def test_ser_json_timedelta_only_applies_to_timedelta_inference(config, expected) -> None:
    """`ser_json_timedelta` should only apply to timedeltas when serializing unknown types (by inference)."""
    ta = TypeAdapter(Any, config=config)

    assert ta.dump_python(TEMPORAL_VALUES, mode='json') == expected
    assert json.loads(ta.dump_json(TEMPORAL_VALUES)) == expected

    temporal_mode = config.get('ser_json_temporal', 'iso8601')
    assert (
        to_jsonable_python(TEMPORAL_VALUES, timedelta_mode=config['ser_json_timedelta'], temporal_mode=temporal_mode)
        == expected
    )
