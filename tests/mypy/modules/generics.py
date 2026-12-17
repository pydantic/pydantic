from typing import Any, Generic, Optional, TypeVar

from typing_extensions import assert_type

from pydantic import BaseModel

Tbody = TypeVar('Tbody')


class Response(BaseModel, Generic[Tbody]):
    url: str
    body: Tbody


class JsonBody(BaseModel):
    raw: str
    data: dict[str, Any]


class HtmlBody(BaseModel):
    raw: str
    doctype: str


class JsonResponse(Response[JsonBody]):
    pass


class HtmlResponse(Response[HtmlBody]):
    def custom_method(self) -> None:
        doctype = self.body.doctype
        print(f'self: {doctype}')


example = {'url': 'foo.com', 'body': {'raw': '..<html>..', 'doctype': 'html'}}

resp = HtmlResponse.model_validate(example)
resp.custom_method()

assert_type(resp.body, HtmlBody)


T = TypeVar('T', int, str)


class HistoryField(BaseModel, Generic[T]):
    value: Optional[T]


class DomainType(HistoryField[int]):
    pass


thing = DomainType(value=None)
assert_type(thing.value, Optional[int])


TElement = TypeVar('TElement', bound='Element')


class Element(BaseModel):
    pass


class ElementWithChildren(Element, Generic[TElement]):
    children: list[TElement] = []


class Child(ElementWithChildren['Child']):
    """https://github.com/pydantic/pydantic/issues/11025"""


child = Child(children=[Child()])
assert_type(child.children, list[Child])

AnyBaseFoo = TypeVar("AnyBaseFoo", bound="BaseFoo")

class BaseFoo:
    pass

class Foo(BaseModel, Generic[AnyBaseFoo]):
    pass  # intentionally empty

assert_type(Foo[BaseFoo](), Foo[BaseFoo])


_ConstructT = TypeVar("_ConstructT", bound=BaseModel)


def construct_via_typevar(model_class: type[_ConstructT]) -> _ConstructT:
    return model_class.model_construct()


assert_type(construct_via_typevar(Foo[BaseFoo]), Foo[BaseFoo])
