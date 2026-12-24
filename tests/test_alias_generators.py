from pydantic.alias_generators import to_snake


def test_to_snake_digit_boundaries():
    assert to_snake('foo123bar') == 'foo_123_bar'
    assert to_snake('FOO123BAR') == 'foo_123_bar'
    assert to_snake('foo123') == 'foo_123'
    assert to_snake('fooBar') == 'foo_bar'
