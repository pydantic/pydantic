from typing_extensions import TypedDict

from pydantic import OnErrorOmit, TypeAdapter


def test_extra_items_on_error_omit() -> None:
    """https://github.com/pydantic/pydantic/issues/14548"""

    class TD(TypedDict, extra_items=OnErrorOmit[int]):
        a: str

    ta = TypeAdapter(TD)

    assert ta.validate_python({'a': 'value', 'valid': 123, 'invalid': 'abc'}) == {'a': 'value', 'valid': 123}
    assert ta.validate_json('{"a": "value", "valid": 123, "invalid": "abc"}') == {'a': 'value', 'valid': 123}

    # The invalid extra item is omitted, not the whole dict:
    assert TypeAdapter(list[TD]).validate_python([{'a': 'value', 'invalid': 'abc'}]) == [{'a': 'value'}]
