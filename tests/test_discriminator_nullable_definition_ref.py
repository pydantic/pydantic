from typing import Annotated, Literal

from pydantic import BaseModel, Field, RootModel


class NullableCat(BaseModel):
    kind: Literal['cat'] | None = 'cat'


class NullableDog(BaseModel):
    kind: Literal['dog'] | None = 'dog'


class NullablePet(BaseModel):
    pet: Annotated[NullableCat | NullableDog, Field(discriminator='kind')]


type CatTag = Literal['cat']
type DogTag = Literal['dog']


class AliasCat(BaseModel):
    kind: CatTag


class AliasDog(BaseModel):
    kind: DogTag


class AliasPet(BaseModel):
    pet: Annotated[AliasCat | AliasDog, Field(discriminator='kind')]


class RootCatTag(RootModel[Literal['cat']]):
    pass


class RootDogTag(RootModel[Literal['dog']]):
    pass


class RootCat(BaseModel):
    kind: RootCatTag


class RootDog(BaseModel):
    kind: RootDogTag


class RootPet(BaseModel):
    pet: Annotated[RootCat | RootDog, Field(discriminator='kind')]


def test_nullable_literal_discriminator() -> None:
    assert NullablePet.model_validate({'pet': {'kind': 'cat'}}).pet.kind == 'cat'


def test_type_alias_literal_discriminator() -> None:
    assert AliasPet.model_validate({'pet': {'kind': 'dog'}}).pet.kind == 'dog'


def test_root_model_literal_discriminator() -> None:
    assert RootPet.model_validate({'pet': {'kind': 'cat'}}).pet.kind.root == 'cat'
