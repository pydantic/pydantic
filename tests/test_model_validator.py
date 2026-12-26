from __future__ import annotations

from typing import Any, cast

import pytest

from pydantic import (
    BaseModel,
    ConfigDict,
    PydanticUserError,
    RootModel,
    ValidationError,
    ValidationInfo,
    ValidatorFunctionWrapHandler,
    model_validator,
)


def test_model_validator_wrap() -> None:
    class Model(BaseModel):
        x: int
        y: int

        @model_validator(mode='wrap')
        @classmethod
        def val_model(cls, values: dict[str, Any] | Model, handler: ValidatorFunctionWrapHandler) -> Model:
            if isinstance(values, dict):
                assert values == {'x': 1, 'y': 2}
                model = handler({'x': 2, 'y': 3})
            else:
                assert values.x == 1
                assert values.y == 2
                model = handler(Model.model_construct(x=2, y=3))
            assert model.x == 2
            assert model.y == 3
            model.x = 20
            model.y = 30
            return model

    assert Model(x=1, y=2).model_dump() == {'x': 20, 'y': 30}
    assert Model.model_validate(Model.model_construct(x=1, y=2)).model_dump() == {'x': 20, 'y': 30}


@pytest.mark.parametrize('classmethod_decorator', [classmethod, lambda x: x])
def test_model_validator_before(classmethod_decorator: Any) -> None:
    class Model(BaseModel):
        x: int
        y: int

        @model_validator(mode='before')
        @classmethod_decorator
        def val_model(cls, values: Any, info: ValidationInfo) -> dict[str, Any] | Model:
            assert not info.context
            if isinstance(values, dict):
                values = cast(dict[str, Any], values)
                values['x'] += 1
                values['y'] += 1
            else:
                assert isinstance(values, Model)
                values.x += 1
                values.y += 1
            return values

    m = Model(x=1, y=2)
    assert m.model_dump() == {'x': 2, 'y': 3}
    # model not changed because we don't revalidate m
    assert Model.model_validate(m).model_dump() == {'x': 2, 'y': 3}


@pytest.mark.parametrize('classmethod_decorator', [classmethod, lambda x: x])
def test_model_validator_before_revalidate_always(classmethod_decorator: Any) -> None:
    class Model(BaseModel, revalidate_instances='always'):
        x: int
        y: int

        @model_validator(mode='before')
        @classmethod_decorator
        def val_model(cls, values: Any, info: ValidationInfo) -> dict[str, Any] | Model:
            assert not info.context
            if isinstance(values, dict):
                values = cast(dict[str, Any], values)
                values['x'] += 1
                values['y'] += 1
            else:
                assert isinstance(values, Model)
                values.x += 1
                values.y += 1
            return values

    assert Model(x=1, y=2).model_dump() == {'x': 2, 'y': 3}
    assert Model.model_validate(Model(x=1, y=2)).model_dump() == {'x': 3, 'y': 4}


def test_model_validator_after() -> None:
    class Model(BaseModel):
        x: int
        y: int

        @model_validator(mode='after')
        def val_model(self, info: ValidationInfo) -> Model:
            assert not info.context
            self.x += 1
            self.y += 1
            return self

    assert Model(x=1, y=2).model_dump() == {'x': 2, 'y': 3}
    assert Model.model_validate(Model(x=1, y=2)).model_dump() == {'x': 3, 'y': 4}


def test_subclass() -> None:
    class Human(BaseModel):
        @model_validator(mode='before')
        @classmethod
        def run_model_validator(cls, values: dict[str, Any]) -> dict[str, Any]:
            values['age'] *= 2
            return values

    class Person(Human):
        age: int

    assert Person(age=28).age == 56


def test_nested_models() -> None:
    calls: list[str] = []

    class Model(BaseModel):
        inner: Model | None

        @model_validator(mode='before')
        @classmethod
        def validate_model_before(cls, values: dict[str, Any]) -> dict[str, Any]:
            calls.append('before')
            return values

        @model_validator(mode='after')
        def validate_model_after(self) -> Model:
            calls.append('after')
            return self

    Model.model_validate({'inner': None})
    assert calls == ['before', 'after']
    calls.clear()

    Model.model_validate({'inner': {'inner': {'inner': None}}})
    assert calls == ['before'] * 3 + ['after'] * 3
    calls.clear()


@pytest.mark.parametrize('explicit_classmethod', [True, False])
@pytest.mark.parametrize('with_info', [True, False])
def test_after_validator_classmethod(explicit_classmethod: bool, with_info: bool) -> None:
    def validator(cls, model, info: ValidationInfo):
        return model

    def validator_no_info(cls, model):
        return model

    func = validator if with_info else validator_no_info

    with pytest.raises(PydanticUserError, check=lambda e: e.code == 'model-after-validator-classmethod'):

        class Model(BaseModel):
            check = model_validator(mode='after')(classmethod(func) if explicit_classmethod else func)


def test_wrap_model_validator_handler_called_twice_via_init() -> None:
    """https://github.com/pydantic/pydantic/issues/12730"""

    class MyModel(BaseModel):
        x: int = 1

        @model_validator(mode='wrap')
        @classmethod
        def my_validator(cls, v, handler):
            return handler(handler(v))

    from_init = MyModel()
    from_validate = MyModel.model_validate({})
    from_json = MyModel.model_validate_json('{}')

    assert from_init.x == 1
    assert from_validate.x == 1
    assert from_json.x == 1
    assert MyModel(x=2).x == 2
    assert MyModel.model_validate({'x': 2}).x == 2
    assert MyModel.model_validate_json('{"x": 2}').x == 2


def test_wrap_model_validator_handler_called_twice_strict() -> None:
    """https://github.com/pydantic/pydantic/issues/12730"""

    class MyModel(BaseModel):
        x: int = 1

        @model_validator(mode='wrap')
        @classmethod
        def my_validator(cls, v, handler):
            return handler(handler(v))

    assert MyModel.model_validate({'x': 2}, strict=True).x == 2
    assert MyModel.model_validate_json('{"x": 2}', strict=True).x == 2
    with pytest.raises(ValidationError, check=lambda e: e.errors()[0]['type'] == 'int_type'):
        MyModel.model_validate({'x': '2'}, strict=True)
    # `__init__` does not enable strict mode; constructor kwargs still coerce.
    assert MyModel(x='2').x == 2  # pyright: ignore[reportArgumentType]


@pytest.mark.parametrize('revalidate_instances', ['never', 'always', 'subclass-instances'])
def test_wrap_model_validator_handler_called_twice_revalidate_instances(revalidate_instances: str) -> None:
    """https://github.com/pydantic/pydantic/issues/12730"""

    class MyModel(BaseModel, revalidate_instances=revalidate_instances):
        x: int = 1

        @model_validator(mode='wrap')
        @classmethod
        def my_validator(cls, v, handler):
            return handler(handler(v))

    instance = MyModel(x=3)
    assert instance.x == 3
    validated = MyModel.model_validate(instance)
    assert validated.x == 3
    if revalidate_instances == 'never':
        assert validated is instance
    elif revalidate_instances == 'always':
        assert validated is not instance
    else:
        assert validated is instance


def test_wrap_model_validator_handler_called_twice_subclass() -> None:
    """https://github.com/pydantic/pydantic/issues/12730"""

    class Parent(BaseModel):
        x: int = 1

        @model_validator(mode='wrap')
        @classmethod
        def my_validator(cls, v, handler):
            return handler(handler(v))

    class Child(Parent):
        y: int = 2

    child = Child()
    assert child.x == 1
    assert child.y == 2
    assert Child.model_validate({'x': 4, 'y': 5}).model_dump() == {'x': 4, 'y': 5}
    assert isinstance(Parent.model_validate(child), Child)


def test_wrap_model_validator_handler_called_twice_nested() -> None:
    """https://github.com/pydantic/pydantic/issues/12730"""

    class Inner(BaseModel):
        x: int

        @model_validator(mode='wrap')
        @classmethod
        def inner_validator(cls, v, handler):
            return handler(handler(v))

    class Outer(BaseModel):
        inner: Inner

        @model_validator(mode='wrap')
        @classmethod
        def outer_validator(cls, v, handler):
            return handler(handler(v))

    from_init = Outer(inner={'x': 1})  # pyright: ignore[reportArgumentType]
    from_validate = Outer.model_validate({'inner': {'x': 1}})
    from_json = Outer.model_validate_json('{"inner": {"x": 1}}')
    nested_instance = Outer(inner=Inner(x=1))

    assert from_init.inner.x == 1
    assert from_validate.inner.x == 1
    assert from_json.inner.x == 1
    assert nested_instance.inner.x == 1


@pytest.mark.parametrize('revalidate_instances', ['never', 'always', 'subclass-instances'])
def test_wrap_model_validator_handler_called_twice_nested_revalidate(revalidate_instances: str) -> None:
    """https://github.com/pydantic/pydantic/issues/12730"""

    class Inner(BaseModel):
        x: int

    class Outer(BaseModel, revalidate_instances=revalidate_instances):
        inner: Inner

        @model_validator(mode='wrap')
        @classmethod
        def outer_validator(cls, v, handler):
            return handler(handler(v))

    outer = Outer(inner={'x': 7})  # pyright: ignore[reportArgumentType]
    assert outer.inner.x == 7
    assert Outer.model_validate(outer).inner.x == 7


def test_wrap_model_validator_handler_called_twice_extra_fields() -> None:
    """https://github.com/pydantic/pydantic/issues/12730"""

    class MyModel(BaseModel):
        model_config = ConfigDict(extra='allow')
        x: int = 1

        @model_validator(mode='wrap')
        @classmethod
        def my_validator(cls, v, handler):
            return handler(handler(v))

    from_init = MyModel(x=1, y=2)  # pyright: ignore[reportCallIssue]
    from_validate = MyModel.model_validate({'x': 1, 'y': 2})
    from_json = MyModel.model_validate_json('{"x": 1, "y": 2}')

    assert from_init.model_extra == {'y': 2}
    assert from_validate.model_extra == {'y': 2}
    assert from_json.model_extra == {'y': 2}
    assert MyModel.model_validate(from_init).model_extra == {'y': 2}


def test_wrap_model_validator_handler_called_twice_idempotent() -> None:
    """https://github.com/pydantic/pydantic/issues/12730"""

    calls: list[str] = []

    class MyModel(BaseModel):
        x: int = 1

        @model_validator(mode='wrap')
        @classmethod
        def my_validator(cls, v, handler):
            calls.append('wrap')
            first = handler(v)
            second = handler(first)
            third = handler(second)
            return third

    instance = MyModel(x=9)
    assert instance.x == 9
    assert calls == ['wrap']
    calls.clear()

    validated = MyModel.model_validate({'x': 9})
    assert validated.x == 9
    assert calls == ['wrap']
    calls.clear()

    again = MyModel.model_validate(instance)
    assert again.x == 9
    assert again is instance
    assert calls == ['wrap']


def test_wrap_model_validator_handler_called_twice_root_model() -> None:
    """https://github.com/pydantic/pydantic/issues/12730"""

    class MyRoot(RootModel[int]):
        @model_validator(mode='wrap')
        @classmethod
        def my_validator(cls, v, handler):
            return handler(handler(v))

    assert MyRoot(1).root == 1
    assert MyRoot.model_validate(2).root == 2
    assert MyRoot.model_validate_json('3').root == 3
    assert MyRoot.model_validate(MyRoot(4)).root == 4


def test_wrap_model_validator_second_handler_call_with_original_input() -> None:
    """https://github.com/pydantic/pydantic/issues/12730"""

    class MyModel(BaseModel):
        x: int = 1

        @model_validator(mode='wrap')
        @classmethod
        def my_validator(cls, v, handler):
            handler(v)
            return handler(v)

    assert MyModel(x=5).x == 5
    assert MyModel.model_validate({'x': 5}).x == 5


def test_wrap_model_validator_handler_instance_does_not_alias_state() -> None:
    """https://github.com/pydantic/pydantic/issues/12730"""

    class MyModel(BaseModel):
        x: int = 1
        ys: list[int] = []

        @model_validator(mode='wrap')
        @classmethod
        def my_validator(cls, v, handler):
            handler(v)
            other = MyModel.model_construct(x=42, ys=[1])
            result = handler(other)
            assert result is not other
            assert result.__dict__ is not other.__dict__
            assert result.__pydantic_fields_set__ is not other.__pydantic_fields_set__
            other.x = 7
            other.__pydantic_fields_set__.add('mutated')
            return result

    instance = MyModel()
    assert instance.x == 42
    assert instance.ys == [1]
    assert 'mutated' not in instance.__pydantic_fields_set__


def test_wrap_model_validator_handler_called_twice_custom_config() -> None:
    """https://github.com/pydantic/pydantic/issues/12730"""

    class MyModel(BaseModel):
        model_config = ConfigDict(strict=True, extra='forbid', revalidate_instances='always')
        x: int

        @model_validator(mode='wrap')
        @classmethod
        def my_validator(cls, v, handler):
            return handler(handler(v))

    instance = MyModel(x=1)
    assert instance.x == 1
    revalidated = MyModel.model_validate(instance)
    assert revalidated.x == 1
    assert revalidated is not instance
    with pytest.raises(ValidationError, check=lambda e: e.errors()[0]['type'] == 'int_type'):
        MyModel.model_validate({'x': '1'})
    with pytest.raises(ValidationError, check=lambda e: e.errors()[0]['type'] == 'extra_forbidden'):
        MyModel.model_validate({'x': 1, 'y': 2})
