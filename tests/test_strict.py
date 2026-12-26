from typing import Annotated, Any

import pytest

from pydantic import BaseModel, ConfigDict, Field, TypeAdapter, ValidationError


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
    """See https://github.com/pydantic/pydantic/issues/14670."""
    from enum import Enum

    from typing_extensions import TypedDict

    from pydantic import AfterValidator, BeforeValidator, WrapValidator

    class Item(BaseModel):
        id: int

    class ItemTD(TypedDict):
        id: int

    class Color(Enum):
        RED = 'red'

    expected_model_inner = TypeAdapter(
        Annotated[Item, Field(strict=True), AfterValidator(lambda v: v)]
    ).core_schema['schema']
    assert expected_model_inner['strict'] is True

    for tp in (
        Annotated[Item, AfterValidator(lambda v: v), Field(strict=True)],
        Annotated[Item, BeforeValidator(lambda v: v), Field(strict=True)],
        Annotated[Item, WrapValidator(lambda v, h: h(v)), Field(strict=True)],
    ):
        adapter = TypeAdapter(tp)
        assert adapter.core_schema['schema']['strict'] is True
        assert adapter.core_schema['schema']['ref'] == expected_model_inner['ref']
        assert adapter.validate_python(Item(id=1)) == Item(id=1)

    nested_adapter = TypeAdapter(
        Annotated[Item, BeforeValidator(lambda v: v), AfterValidator(lambda v: v), Field(strict=True)]
    )
    assert nested_adapter.core_schema['schema']['schema']['strict'] is True
    assert nested_adapter.core_schema['schema']['schema']['ref'] == expected_model_inner['ref']
    assert nested_adapter.validate_python(Item(id=1)) == Item(id=1)

    # Original Item schema must remain unmodified (no strict key leaked onto shared definition)
    assert 'strict' not in TypeAdapter(Item).core_schema

    td_adapter = TypeAdapter(Annotated[ItemTD, AfterValidator(lambda v: v), Field(strict=True)])
    assert td_adapter.core_schema['schema']['strict'] is True
    assert td_adapter.validate_python({'id': 1}) == {'id': 1}

    enum_adapter = TypeAdapter(Annotated[Color, AfterValidator(lambda v: v), Field(strict=True)])
    assert enum_adapter.core_schema['schema']['strict'] is True
    assert enum_adapter.validate_python(Color.RED) is Color.RED
