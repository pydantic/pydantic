from enum import Enum
from typing import Annotated, Any, TypedDict

import pytest

from pydantic import (
    AfterValidator,
    BaseModel,
    BeforeValidator,
    ConfigDict,
    Field,
    TypeAdapter,
    ValidationError,
    WrapValidator,
)


@pytest.fixture(scope='session', name='ModelWithStrictField')
def model_with_strict_field():
    class ModelWithStrictField(BaseModel):
        a: Annotated[int, Field(strict=True)]

    return ModelWithStrictField


@pytest.mark.parametrize(
    'value',
    [
        '1',
        True,
        1.0,
    ],
)
def test_parse_strict_mode_on_field_invalid(value: Any, ModelWithStrictField: type[BaseModel]) -> None:
    with pytest.raises(ValidationError) as exc_info:
        ModelWithStrictField(a=value)
    assert exc_info.value.errors(include_url=False) == [
        {'type': 'int_type', 'loc': ('a',), 'msg': 'Input should be a valid integer', 'input': value}
    ]


def test_parse_strict_mode_on_field_valid(ModelWithStrictField: type[BaseModel]) -> None:
    value = ModelWithStrictField(a=1)
    assert value.model_dump() == {'a': 1}


@pytest.fixture(scope='session', name='ModelWithStrictConfig')
def model_with_strict_config_false():
    class ModelWithStrictConfig(BaseModel):
        a: int
        # strict=False overrides the Config
        b: Annotated[int, Field(strict=False)]
        # strict=None or not including it is equivalent
        # lets this field be overridden by the Config
        c: Annotated[int, Field(strict=None)]
        d: Annotated[int, Field()]

        model_config = ConfigDict(strict=True)

    return ModelWithStrictConfig


def test_parse_model_with_strict_config_enabled(ModelWithStrictConfig: type[BaseModel]) -> None:
    with pytest.raises(ValidationError) as exc_info:
        ModelWithStrictConfig(a='1', b=2, c=3, d=4)
    assert exc_info.value.errors(include_url=False) == [
        {'type': 'int_type', 'loc': ('a',), 'msg': 'Input should be a valid integer', 'input': '1'}
    ]
    with pytest.raises(ValidationError) as exc_info:
        ModelWithStrictConfig(a=1, b=2, c='3', d=4)
    assert exc_info.value.errors(include_url=False) == [
        {'type': 'int_type', 'loc': ('c',), 'msg': 'Input should be a valid integer', 'input': '3'}
    ]
    with pytest.raises(ValidationError) as exc_info:
        ModelWithStrictConfig(a=1, b=2, c=3, d='4')
    assert exc_info.value.errors(include_url=False) == [
        {'type': 'int_type', 'loc': ('d',), 'msg': 'Input should be a valid integer', 'input': '4'}
    ]
    values = [
        ModelWithStrictConfig(a=1, b='2', c=3, d=4),
        ModelWithStrictConfig(a=1, b=2, c=3, d=4),
    ]
    assert all(v.model_dump() == {'a': 1, 'b': 2, 'c': 3, 'd': 4} for v in values)


def test_parse_model_with_strict_config_disabled(ModelWithStrictConfig: type[BaseModel]) -> None:
    class Model(ModelWithStrictConfig):
        model_config = ConfigDict(strict=False)

    values = [
        Model(a='1', b=2, c=3, d=4),
        Model(a=1, b=2, c='3', d=4),
        Model(a=1, b=2, c=3, d='4'),
        Model(a=1, b='2', c=3, d=4),
        Model(a=1, b=2, c=3, d=4),
    ]
    assert all(v.model_dump() == {'a': 1, 'b': 2, 'c': 3, 'd': 4} for v in values)


def test_strict_after_function_validator_on_definition_ref() -> None:
    """https://github.com/pydantic/pydantic/issues/14670"""

    class Item(BaseModel):
        id: int

    class ItemTD(TypedDict):
        id: int

    class Color(Enum):
        RED = 'red'

    def identity(value: Any) -> Any:
        return value

    def wrap_identity(value: Any, handler: Any) -> Any:
        return handler(value)

    annotations = [
        Annotated[Item, AfterValidator(identity), Field(strict=True)],
        Annotated[Item, BeforeValidator(identity), Field(strict=True)],
        Annotated[Item, WrapValidator(wrap_identity), Field(strict=True)],
        Annotated[ItemTD, AfterValidator(identity), Field(strict=True)],
        Annotated[Color, AfterValidator(identity), Field(strict=True)],
        Annotated[Annotated[Item, AfterValidator(identity)], Field(strict=True)],
        Annotated[int, AfterValidator(identity), Field(strict=True)],
    ]
    for annotation in annotations:
        TypeAdapter(annotation)

    item = Item(id=1)
    ta_item = TypeAdapter(Annotated[Item, AfterValidator(identity), Field(strict=True)])
    assert ta_item.validate_python(item) == item
    assert ta_item.validate_python({'id': 1}) == item
    with pytest.raises(ValidationError):
        ta_item.validate_python({'id': 'nope'})

    ta_color = TypeAdapter(Annotated[Color, AfterValidator(identity), Field(strict=True)])
    assert ta_color.validate_python(Color.RED) is Color.RED
    with pytest.raises(ValidationError):
        ta_color.validate_python('red')

    ta_int = TypeAdapter(Annotated[int, AfterValidator(identity), Field(strict=True)])
    assert ta_int.validate_python(1) == 1
    with pytest.raises(ValidationError):
        ta_int.validate_python('1')

    # Strict before the validator already worked; keep that order behaving the same way.
    ta_color_first = TypeAdapter(Annotated[Color, Field(strict=True), AfterValidator(identity)])
    assert ta_color_first.validate_python(Color.RED) is Color.RED
    with pytest.raises(ValidationError):
        ta_color_first.validate_python('red')
