"""https://github.com/pydantic/pydantic/issues/14556"""

from typing import Generic, TypeVar, assert_type

from pydantic import BaseModel, RootModel

T = TypeVar('T')
ModelT = TypeVar('ModelT', bound='Model')
RootT = TypeVar('RootT', bound='Root')


class Model(BaseModel):
    a: int = 1


class SubModel(Model):
    b: str = ''


class GenericModel(BaseModel, Generic[T]):
    a: T


class Root(RootModel[int]):
    pass


def construct_model(model_class: type[ModelT], model: ModelT) -> None:
    assert_type(model_class.model_construct(a=1), ModelT)
    assert_type(model.model_construct(a=1), ModelT)


def construct_root(root_class: type[RootT]) -> None:
    assert_type(root_class.model_construct(1), RootT)


def construct_generic(model_class: type[GenericModel[T]], a: T) -> None:
    assert_type(model_class.model_construct(a=a), GenericModel[T])


assert_type(Model.model_construct(), Model)
assert_type(Model().model_construct(), Model)
assert_type(SubModel.model_construct(a=1, b=''), SubModel)
assert_type(SubModel().model_construct(), SubModel)
assert_type(GenericModel[int].model_construct(a=1), GenericModel[int])
assert_type(GenericModel.model_construct(a='a'), GenericModel[str])
assert_type(Root.model_construct(1), Root)

SubModel.model_construct(a='a')
# MYPY: error: Argument "a" to "model_construct" of "SubModel" has incompatible type "str"; expected "int"  [arg-type]
