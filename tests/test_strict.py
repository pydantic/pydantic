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


@pytest.mark.parametrize(
    'validator',
    [
        AfterValidator(lambda v: v),
        BeforeValidator(lambda v: v),
        WrapValidator(lambda v, h: h(v)),
    ],
    ids=['after', 'before', 'wrap'],
)
def test_strict_after_function_validator_on_definition_ref(validator: Any) -> None:
    class Item(BaseModel):
        id: int

    class ItemTD(TypedDict):
        id: int

    class Color(Enum):
        RED = 'red'

    item_ta = TypeAdapter(Annotated[Item, validator, Field(strict=True)])
    assert item_ta.core_schema['schema']['strict'] is True  # type: ignore[typeddict-item]
    assert item_ta.validate_python(Item(id=1)) == Item(id=1)

    td_ta = TypeAdapter(Annotated[ItemTD, validator, Field(strict=True)])
    assert td_ta.core_schema['schema']['strict'] is True  # type: ignore[typeddict-item]
    assert td_ta.validate_python({'id': 1}) == {'id': 1}

    enum_ta = TypeAdapter(Annotated[Color, validator, Field(strict=True)])
    assert enum_ta.core_schema['schema']['strict'] is True  # type: ignore[typeddict-item]
    assert enum_ta.validate_python(Color.RED) is Color.RED
    with pytest.raises(ValidationError):
        enum_ta.validate_python('red')


def test_strict_after_chained_validators_and_alias() -> None:
    class Item(BaseModel):
        id: int

    ValidatedItem = Annotated[Item, AfterValidator(lambda v: v)]
    ta_alias = TypeAdapter(Annotated[ValidatedItem, Field(strict=True)])
    assert ta_alias.core_schema['schema']['strict'] is True  # type: ignore[typeddict-item]
    assert ta_alias.validate_python(Item(id=1)) == Item(id=1)

    ta_chained = TypeAdapter(
        Annotated[Item, BeforeValidator(lambda v: v), AfterValidator(lambda v: v), Field(strict=True)]
    )
    assert ta_chained.core_schema['schema']['schema']['strict'] is True  # type: ignore[typeddict-item]
    assert ta_chained.validate_python(Item(id=1)) == Item(id=1)
