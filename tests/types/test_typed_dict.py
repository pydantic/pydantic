from datetime import timedelta

from typing_extensions import TypedDict

from pydantic import OnErrorOmit, TypeAdapter, with_config


def test_extra_items_on_error_omit() -> None:
    """https://github.com/pydantic/pydantic/issues/14548"""

    class TD(TypedDict, extra_items=OnErrorOmit[int]):
        a: str

    ta = TypeAdapter(TD)

    assert ta.validate_python({'a': 'value', 'valid': 123, 'invalid': 'abc'}) == {'a': 'value', 'valid': 123}
    assert ta.validate_json('{"a": "value", "valid": 123, "invalid": "abc"}') == {'a': 'value', 'valid': 123}

    # The invalid extra item is omitted, not the whole dict:
    assert TypeAdapter(list[TD]).validate_python([{'a': 'value', 'invalid': 'abc'}]) == [{'a': 'value'}]


def test_config_used_for_serialization() -> None:
    @with_config(ser_json_timedelta='float')
    class TD(TypedDict):
        a: timedelta

    class Outer(TypedDict):
        td: TD
        b: timedelta

    value = TD(a=timedelta(seconds=90))

    assert TypeAdapter(TD).dump_json(value) == b'{"a":90.0}'
    # The config of the nested `TypedDict` only applies to its own fields:
    assert TypeAdapter(Outer).dump_json({'td': value, 'b': timedelta(seconds=90)}) == b'{"td":{"a":90.0},"b":"PT1M30S"}'
