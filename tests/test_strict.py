from enum import Enum
from typing import Annotated, Any, TypedDict

import pytest
from typing_extensions import TypeAliasType

from pydantic import (
    AfterValidator,
    BaseModel,
    BeforeValidator,
    ConfigDict,
    Field,
    Strict,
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
)
@pytest.mark.parametrize('strict_meta', [Field(strict=True), Strict(), Strict])
def test_strict_after_function_validator_on_definition_ref_types(validator: Any, strict_meta: Any) -> None:
    class Item(BaseModel):
        id: int

    class ItemTD(TypedDict):
        id: int

    class Color(Enum):
        RED = 'red'

    item_ta = TypeAdapter(Annotated[Item, validator, strict_meta])
    assert item_ta.core_schema['schema']['strict'] is True
    assert item_ta.validate_python(Item(id=1)) == Item(id=1)

    td_ta = TypeAdapter(Annotated[ItemTD, validator, strict_meta])
    assert td_ta.core_schema['schema']['strict'] is True
    assert td_ta.validate_python({'id': 1}) == {'id': 1}

    enum_ta = TypeAdapter(Annotated[Color, validator, strict_meta])
    assert enum_ta.core_schema['schema']['strict'] is True
    assert enum_ta.validate_python(Color.RED) is Color.RED
    with pytest.raises(ValidationError):
        enum_ta.validate_python('red')


def test_strict_after_function_validator_on_model_field_and_aliases() -> None:
    class Color(Enum):
        RED = 'red'

    class Item(BaseModel):
        id: int

    called: list[Any] = []

    def track(v: Any) -> Any:
        called.append(v)
        return v

    ValidatedColor = Annotated[Color, AfterValidator(track)]
    ExplicitColorAlias = TypeAliasType('ExplicitColorAlias', Annotated[Color, AfterValidator(track)])
    ValidatedItem = Annotated[Item, AfterValidator(track)]
    ExplicitItemAlias = TypeAliasType('ExplicitItemAlias', Annotated[Item, AfterValidator(track)])

    class Container(BaseModel):
        lax_color: Color
        strict_color: Annotated[Color, BeforeValidator(lambda v: v), AfterValidator(track), Field(strict=True)]
        nullable_strict_color: Annotated[Color | None, AfterValidator(lambda v: v), Field(strict=True)] = None
        alias_strict_color: Annotated[ValidatedColor, Field(strict=True)]
        type_alias_strict_color: Annotated[ExplicitColorAlias, Field(strict=True)]
        alias_strict_item: Annotated[ValidatedItem, Field(strict=True)]
        type_alias_strict_item: Annotated[ExplicitItemAlias, Field(strict=True)]

    c = Container(
        lax_color='red',  # type: ignore[arg-type]
        strict_color=Color.RED,
        nullable_strict_color=None,
        alias_strict_color=Color.RED,
        type_alias_strict_color=Color.RED,
        alias_strict_item=Item(id=1),
        type_alias_strict_item=Item(id=2),
    )
    assert c.lax_color is Color.RED
    assert c.strict_color is Color.RED
    assert c.alias_strict_color is Color.RED
    assert c.type_alias_strict_color is Color.RED
    assert c.alias_strict_item == Item(id=1)
    assert c.type_alias_strict_item == Item(id=2)
    assert called == [Color.RED, Color.RED, Color.RED, Item(id=1), Item(id=2)]

    # Strictness is enforced on each strict field without mutating lax_color's shared definition
    with pytest.raises(ValidationError):
        Container(
            lax_color='red',  # type: ignore[arg-type]
            strict_color='red',  # type: ignore[arg-type]
            alias_strict_color=Color.RED,
            type_alias_strict_color=Color.RED,
            alias_strict_item=Item(id=1),
            type_alias_strict_item=Item(id=2),
        )
    with pytest.raises(ValidationError):
        Container(
            lax_color='red',  # type: ignore[arg-type]
            strict_color=Color.RED,
            nullable_strict_color='red',  # type: ignore[arg-type]
            alias_strict_color=Color.RED,
            type_alias_strict_color=Color.RED,
            alias_strict_item=Item(id=1),
            type_alias_strict_item=Item(id=2),
        )
    with pytest.raises(ValidationError):
        Container(
            lax_color='red',  # type: ignore[arg-type]
            strict_color=Color.RED,
            alias_strict_color='red',  # type: ignore[arg-type]
            type_alias_strict_color=Color.RED,
            alias_strict_item=Item(id=1),
            type_alias_strict_item=Item(id=2),
        )
    with pytest.raises(ValidationError):
        Container(
            lax_color='red',  # type: ignore[arg-type]
            strict_color=Color.RED,
            alias_strict_color=Color.RED,
            type_alias_strict_color='red',  # type: ignore[arg-type]
            alias_strict_item=Item(id=1),
            type_alias_strict_item=Item(id=2),
        )

    assert Container.model_json_schema()


def test_strict_false_after_function_validator_overrides_model_config() -> None:
    class Color(Enum):
        RED = 'red'

    class StrictParent(BaseModel):
        model_config = ConfigDict(strict=True)
        relaxed_color: Annotated[Color, AfterValidator(lambda v: v), Field(strict=False)]

    p = StrictParent(relaxed_color='red')  # type: ignore[arg-type]
    assert p.relaxed_color is Color.RED
