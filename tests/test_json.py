import json
import math
import re
from collections import Counter, OrderedDict
from collections.abc import Generator
from datetime import UTC, date, datetime, time, timedelta, timezone
from decimal import Decimal
from enum import Enum
from ipaddress import IPv4Address, IPv4Interface, IPv4Network, IPv6Address, IPv6Interface, IPv6Network
from re import Pattern
from typing import Annotated, Any, Literal, Optional, Union
from uuid import UUID

import pytest
from pydantic_core import CoreSchema, PydanticSerializationError, SchemaSerializer, core_schema, to_json

from pydantic import (
    AfterValidator,
    BaseModel,
    ConfigDict,
    Field,
    GetCoreSchemaHandler,
    GetJsonSchemaHandler,
    Json,
    NameEmail,
    PlainSerializer,
    RootModel,
    TypeAdapter,
    ValidationError,
    WrapSerializer,
)
from pydantic._internal._config import ConfigWrapper
from pydantic._internal._generate_schema import GenerateSchema
from pydantic.functional_serializers import (
    field_serializer,
)
from pydantic.json_schema import JsonSchemaValue
from pydantic.types import SecretBytes, SecretStr, condecimal

try:
    import email_validator
except ImportError:
    email_validator = None


pytestmark = pytest.mark.filterwarnings('ignore::DeprecationWarning')


class MyEnum(Enum):
    foo = 'bar'
    snap = 'crackle'


class MyModel(BaseModel):
    a: str = 'b'
    c: str = 'd'


@pytest.mark.parametrize(
    'field_type,mapping_type',
    [
        (dict[int | str, int], dict),
        (Any, dict),
        (Counter[int | str], Counter),
        (OrderedDict[int | str, int], OrderedDict),
    ],
)
def test_json_dictionary_key_collision(field_type: Any, mapping_type: type) -> None:
    """https://github.com/pydantic/pydantic/issues/14329"""
    adapter = TypeAdapter(field_type)
    data = mapping_type({1: 11, '1': 22})

    assert adapter.dump_python(data) == data
    with pytest.raises(PydanticSerializationError, match='Duplicate JSON object key') as exc_info:
        adapter.dump_json(data)
    assert exc_info.value.args == (str(exc_info.value),)
    with pytest.raises(PydanticSerializationError, match='Duplicate JSON object key'):
        adapter.dump_python(data, mode='json')
    with pytest.raises(PydanticSerializationError, match='Duplicate JSON object key'):
        to_json(data)

    class Model(BaseModel):
        records: field_type

    with pytest.raises(PydanticSerializationError, match='Duplicate JSON object key'):
        Model(records=data).model_dump_json()

    assert adapter.dump_json(data, exclude={'1'}) == b'{"1":11}'
    assert adapter.dump_python(data, mode='json', exclude={'1'}) == {'1': 11}
    assert adapter.dump_json(mapping_type({1: 11, '2': 22})) == b'{"1":11,"2":22}'


def test_json_custom_key_serializer_collision() -> None:
    """https://github.com/pydantic/pydantic/issues/14329"""
    key_type = Annotated[str, PlainSerializer(str.lower)]
    adapter = TypeAdapter(dict[key_type, int])
    with pytest.raises(PydanticSerializationError, match='Duplicate JSON object key'):
        adapter.dump_json({'A': 1, 'a': 2})


@pytest.mark.parametrize('serialization', ['plain', 'wrap', 'round_trip'])
def test_json_union_collision_stops_serialization(serialization: str) -> None:
    key_type = Annotated[str, PlainSerializer(str.lower)]
    masked_value = Annotated[str, PlainSerializer(lambda _: '***')]
    dictionary = dict[key_type, masked_value]
    data = {'A': 'first', 'a': 'second'}
    round_trip = serialization == 'round_trip'
    if round_trip:
        # Both nested JSON serializers must preserve the duplicate-key error.
        adapter = TypeAdapter(Json[list[Json[dictionary]]] | int)
        data = [data]
    elif serialization == 'wrap':
        schema = Annotated[dictionary, WrapSerializer(lambda value, handler: handler(value))]
        adapter = TypeAdapter(schema | int)
    else:
        adapter = TypeAdapter(dictionary | int)

    with pytest.raises(PydanticSerializationError, match='Duplicate JSON object key'):
        adapter.dump_json(data, round_trip=round_trip, warnings=False)
    with pytest.raises(PydanticSerializationError, match='Duplicate JSON object key'):
        adapter.dump_python(data, mode='json', round_trip=round_trip, warnings=False)


def test_json_tagged_union_collision_stops_serialization() -> None:
    key_type = Annotated[str, PlainSerializer(str.lower)]
    masked_value = Annotated[str, PlainSerializer(lambda _: '***')]

    class Record(BaseModel):
        kind: Literal['record']
        fields: dict[key_type, masked_value]

    class Number(BaseModel):
        kind: Literal['number']
        value: int

    adapter = TypeAdapter(Annotated[Record | Number, Field(discriminator='kind')])
    record = Record(kind='record', fields={'A': 'first', 'a': 'second'})
    with pytest.raises(PydanticSerializationError, match='Duplicate JSON object key'):
        adapter.dump_json(record, warnings=False)


def test_json_lossy_string_key_collision() -> None:
    """https://github.com/pydantic/pydantic/issues/14329"""
    adapter = TypeAdapter(dict[str, int])
    assert adapter.dump_json({'café': 1, '河': 2}) == '{"café":1,"河":2}'.encode()
    with pytest.raises(PydanticSerializationError, match='Duplicate JSON object key'):
        adapter.dump_json({chr(0xD800): 1, chr(0xD801): 2})


@pytest.mark.parametrize('use_inference', [False, True])
def test_json_dictionary_key_snapshot(use_inference: bool) -> None:
    """https://github.com/pydantic/pydantic/issues/14329"""
    expected = {key: i for i, key in enumerate('abcde')}
    data: dict[str, Any] = dict(expected)

    def reinsert_first_key() -> None:
        del data['a']
        data['a'] = 100

    if use_inference:
        data['a'] = object()

        def fallback(value: Any) -> int:
            reinsert_first_key()
            return 0

        dumped = to_json(data, fallback=fallback)
    else:

        def serialize_value(value: int) -> int:
            if value == 0:
                reinsert_first_key()
            return value

        adapter = TypeAdapter(dict[str, Annotated[int, PlainSerializer(serialize_value)]])
        dumped = adapter.dump_json(data)

    assert json.loads(dumped, object_pairs_hook=list) == list(expected.items())
    assert data['a'] == 100


@pytest.mark.parametrize('offset', [-2670, -30, 32, 1172])
def test_json_datetime_offset_seconds(offset: int) -> None:
    """https://github.com/pydantic/pydantic/issues/14431"""
    adapter = TypeAdapter(datetime)
    value = datetime(1960, 6, 1, 12, 0, 0, 123456, tzinfo=timezone(timedelta(seconds=offset)))
    formatted = value.isoformat()
    dumped = adapter.dump_json(value)

    assert dumped == json.dumps(formatted).encode()
    assert adapter.dump_python(value, mode='json') == formatted
    assert TypeAdapter(dict[datetime, int]).dump_python({value: 1}, mode='json') == {formatted: 1}
    assert adapter.validate_json(dumped, strict=True).isoformat() == formatted
    assert adapter.validate_python(formatted).isoformat() == formatted
    assert adapter.validate_python(formatted.encode()).isoformat() == formatted


@pytest.mark.parametrize('suffix', ['+00:00:60', '+00:00:3', '+00:00:30x', '+00:00:+3', 'Z:30'])
def test_json_datetime_invalid_offset_seconds(suffix: str) -> None:
    """https://github.com/pydantic/pydantic/issues/14431"""
    with pytest.raises(ValidationError):
        TypeAdapter(datetime).validate_json(json.dumps(f'1960-06-01T12:00:00{suffix}'))


@pytest.mark.parametrize('cat_tag,dog_tag,wrong_tag', [('cat', 'dog', 'bird'), (0, 1, True), (False, True, 1)])
def test_json_literal_enum_round_trip(cat_tag: Any, dog_tag: Any, wrong_tag: Any) -> None:
    """https://github.com/pydantic/pydantic/issues/14228"""
    Kind = Enum('Kind', {'CAT': cat_tag, 'DOG': dog_tag})

    class Cat(BaseModel):
        kind: Literal[Kind.CAT]

    class Dog(BaseModel):
        kind: Literal[Kind.DOG]

    adapter = TypeAdapter(Annotated[Cat | Dog, Field(discriminator='kind')])
    dog = Dog(kind=Kind.DOG)

    assert adapter.validate_json(adapter.dump_json(dog), strict=True) == dog
    assert Dog.model_validate_json(dog.model_dump_json()) == dog
    with pytest.raises(ValidationError):
        adapter.validate_python({'kind': dog_tag})
    with pytest.raises(ValidationError):
        adapter.validate_json(json.dumps({'kind': wrong_tag}))


def test_json_ambiguous_literal_enum_tags() -> None:
    """https://github.com/pydantic/pydantic/issues/14228"""

    class First(Enum):
        MEMBER = 'shared'

    class Second(Enum):
        MEMBER = 'shared'

    class FirstModel(BaseModel):
        kind: Literal[First.MEMBER]

    class SecondModel(BaseModel):
        kind: Literal[Second.MEMBER]

    adapter = TypeAdapter(Annotated[FirstModel | SecondModel, Field(discriminator='kind')])
    with pytest.raises(ValidationError, match='union_tag_invalid'):
        adapter.validate_json('{"kind":"shared"}')


def test_json_literal_enum_fallback_preserves_smart_union_preference() -> None:
    """https://github.com/pydantic/pydantic/issues/14228"""

    class Kind(Enum):
        DOG = 'dog'

    assert TypeAdapter(Literal[Kind.DOG] | str).validate_json('"dog"') == 'dog'
    assert TypeAdapter(Literal[Kind.DOG] | Literal['dog']).validate_json('"dog"') == 'dog'


def test_json_large_integer_literal_enum_tag() -> None:
    """https://github.com/pydantic/pydantic/issues/14228"""

    class Kind(Enum):
        DOG = 2**80

    class Cat(BaseModel):
        kind: Literal[0]

    class Dog(BaseModel):
        kind: Literal[Kind.DOG]

    adapter = TypeAdapter(Annotated[Cat | Dog, Field(discriminator='kind')])
    dog = Dog(kind=Kind.DOG)
    assert adapter.validate_json(adapter.dump_json(dog)) == dog


@pytest.mark.parametrize(
    'ser_type,gen_value,json_output',
    [
        (UUID, lambda: UUID('ebcdab58-6eb8-46fb-a190-d07a33e9eac8'), b'"ebcdab58-6eb8-46fb-a190-d07a33e9eac8"'),
        (IPv4Address, lambda: '192.168.0.1', b'"192.168.0.1"'),
        (SecretStr, lambda: SecretStr('abcd'), b'"**********"'),
        (SecretStr, lambda: SecretStr(''), b'""'),
        (SecretBytes, lambda: SecretBytes(b'xyz'), b'"**********"'),
        (SecretBytes, lambda: SecretBytes(b''), b'""'),
        (IPv6Address, lambda: IPv6Address('::1:0:1'), b'"::1:0:1"'),
        (IPv4Interface, lambda: IPv4Interface('192.168.0.0/24'), b'"192.168.0.0/24"'),
        (IPv6Interface, lambda: IPv6Interface('2001:db00::/120'), b'"2001:db00::/120"'),
        (IPv4Network, lambda: IPv4Network('192.168.0.0/24'), b'"192.168.0.0/24"'),
        (IPv6Network, lambda: IPv6Network('2001:db00::/120'), b'"2001:db00::/120"'),
        (datetime, lambda: datetime(2032, 1, 1, 1, 1), b'"2032-01-01T01:01:00"'),
        (datetime, lambda: datetime(2032, 1, 1, 1, 1, tzinfo=UTC), b'"2032-01-01T01:01:00Z"'),
        (datetime, lambda: datetime(2032, 1, 1), b'"2032-01-01T00:00:00"'),
        (time, lambda: time(12, 34, 56), b'"12:34:56"'),
        (timedelta, lambda: timedelta(days=12, seconds=34, microseconds=56), b'"P12DT34.000056S"'),
        (timedelta, lambda: timedelta(seconds=-1), b'"-PT1S"'),
        (set, lambda: {1, 2, 3}, b'[1,2,3]'),
        (frozenset, lambda: frozenset([1, 2, 3]), b'[1,2,3]'),
        (Generator[int, None, None], lambda: (v for v in range(4)), b'[0,1,2,3]'),
        (bytes, lambda: b'this is bytes', b'"this is bytes"'),
        (Decimal, lambda: Decimal('12.34'), b'"12.34"'),
        (MyModel, lambda: MyModel(), b'{"a":"b","c":"d"}'),
        (MyEnum, lambda: MyEnum.foo, b'"bar"'),
        (Pattern, lambda: re.compile('^regex$'), b'"^regex$"'),
    ],
)
def test_json_serialization(ser_type, gen_value, json_output):
    ta: TypeAdapter[Any] = TypeAdapter(ser_type)
    assert ta.dump_json(gen_value()) == json_output


@pytest.mark.skipif(not email_validator, reason='email_validator not installed')
def test_json_serialization_email():
    config_wrapper = ConfigWrapper({'arbitrary_types_allowed': False})
    gen = GenerateSchema(config_wrapper, None)
    schema = gen.generate_schema(NameEmail)
    serializer = SchemaSerializer(schema)
    assert serializer.to_json(NameEmail('foo bar', 'foobaR@example.com')) == b'"foo bar <foobaR@example.com>"'


def test_model_encoding():
    class ModelA(BaseModel):
        x: int
        y: str

    class Model(BaseModel):
        a: float
        b: bytes
        c: Decimal
        d: ModelA

    m = Model(a=10.2, b='foobar', c='10.2', d={'x': 123, 'y': '123'})
    assert m.model_dump() == {'a': 10.2, 'b': b'foobar', 'c': Decimal('10.2'), 'd': {'x': 123, 'y': '123'}}
    assert m.model_dump_json() == '{"a":10.2,"b":"foobar","c":"10.2","d":{"x":123,"y":"123"}}'
    assert m.model_dump_json(exclude={'b'}) == '{"a":10.2,"c":"10.2","d":{"x":123,"y":"123"}}'


def test_subclass_encoding():
    class SubDate(datetime):
        @classmethod
        def __get_pydantic_core_schema__(cls, source_type: Any, handler: GetCoreSchemaHandler) -> CoreSchema:
            def val(v: datetime) -> SubDate:
                return SubDate.fromtimestamp(v.timestamp())

            return core_schema.no_info_after_validator_function(val, handler(datetime))

    class Model(BaseModel):
        a: datetime
        b: SubDate

    m = Model(a=datetime(2032, 1, 1, 1, 1), b=SubDate(2020, 2, 29, 12, 30))
    assert m.model_dump() == {'a': datetime(2032, 1, 1, 1, 1), 'b': SubDate(2020, 2, 29, 12, 30)}
    assert m.model_dump_json() == '{"a":"2032-01-01T01:01:00","b":"2020-02-29T12:30:00"}'


def test_subclass_custom_encoding():
    class SubDt(datetime):
        @classmethod
        def __get_pydantic_core_schema__(cls, source_type: Any, handler: GetCoreSchemaHandler) -> CoreSchema:
            def val(v: datetime) -> SubDt:
                return SubDt.fromtimestamp(v.timestamp())

            return core_schema.no_info_after_validator_function(val, handler(datetime))

    class SubDelta(timedelta):
        @classmethod
        def __get_pydantic_core_schema__(cls, source_type: Any, handler: GetCoreSchemaHandler) -> CoreSchema:
            def val(v: timedelta) -> SubDelta:
                return cls(seconds=v.total_seconds())

            return core_schema.no_info_after_validator_function(val, handler(timedelta))

    class Model(BaseModel):
        a: SubDt
        b: SubDelta

        @field_serializer('a', when_used='json')
        def serialize_a(self, v: SubDt, _info):
            return v.strftime('%a, %d %b %C %H:%M:%S')

        model_config = ConfigDict(ser_json_timedelta='float')

    m = Model(a=SubDt(2032, 1, 1, 1, 1), b=SubDelta(hours=100))
    assert m.model_dump() == {'a': SubDt(2032, 1, 1, 1, 1), 'b': SubDelta(days=4, seconds=14400)}
    assert m.model_dump(mode='json') == {'a': 'Thu, 01 Jan 20 01:01:00', 'b': 360000.0}
    assert m.model_dump_json() == '{"a":"Thu, 01 Jan 20 01:01:00","b":360000.0}'


def test_custom_encoder():
    class Model(BaseModel):
        x: timedelta
        y: Decimal
        z: date

        @field_serializer('x')
        def serialize_x(self, v: timedelta, _info):
            return f'{v.total_seconds():0.3f}s'

        @field_serializer('y')
        def serialize_y(self, v: Decimal, _info):
            return 'a decimal'

    assert Model(x=123, y=5, z='2032-06-01').model_dump_json() == '{"x":"123.000s","y":"a decimal","z":"2032-06-01"}'


def test_iso_timedelta_simple():
    class Model(BaseModel):
        x: timedelta

    m = Model(x=123)
    json_data = m.model_dump_json()
    assert json_data == '{"x":"PT2M3S"}'
    assert Model.model_validate_json(json_data).x == timedelta(seconds=123)


def test_con_decimal_encode() -> None:
    """
    Makes sure a decimal with decimal_places = 0, as well as one with places
    can handle a encode/decode roundtrip.
    """

    class Obj(BaseModel):
        id: condecimal(gt=0, max_digits=22, decimal_places=0)
        price: Decimal = Decimal('0.01')

    json_data = '{"id":"1","price":"0.01"}'
    assert Obj(id=1).model_dump_json() == json_data
    assert Obj.model_validate_json(json_data) == Obj(id=1)


def test_json_encoder_simple_inheritance():
    class Parent(BaseModel):
        dt: datetime = datetime.now()
        timedt: timedelta = timedelta(hours=100)

        @field_serializer('dt')
        def serialize_dt(self, _v: datetime, _info):
            return 'parent_encoder'

    class Child(Parent):
        @field_serializer('timedt')
        def serialize_timedt(self, _v: timedelta, _info):
            return 'child_encoder'

    assert Child().model_dump_json() == '{"dt":"parent_encoder","timedt":"child_encoder"}'


def test_json_nested_encode_models():
    class Phone(BaseModel):
        manufacturer: str
        number: int

    class User(BaseModel):
        name: str
        SSN: int
        birthday: datetime
        phone: Phone
        friend: Optional['User'] = None

        @field_serializer('birthday')
        def serialize_birthday(self, v: datetime, _info):
            return v.timestamp()

        @field_serializer('phone', when_used='unless-none')
        def serialize_phone(self, v: Phone, _info):
            return v.number

        @field_serializer('friend', when_used='unless-none')
        def serialize_user(self, v, _info):
            return v.SSN

    User.model_rebuild()

    iphone = Phone(manufacturer='Apple', number=18002752273)
    galaxy = Phone(manufacturer='Samsung', number=18007267864)

    timon = User(name='Timon', SSN=123, birthday=datetime(1993, 6, 1, tzinfo=UTC), phone=iphone)
    pumbaa = User(name='Pumbaa', SSN=234, birthday=datetime(1993, 5, 15, tzinfo=UTC), phone=galaxy)

    timon.friend = pumbaa

    assert iphone.model_dump_json() == '{"manufacturer":"Apple","number":18002752273}'
    assert (
        pumbaa.model_dump_json()
        == '{"name":"Pumbaa","SSN":234,"birthday":737424000.0,"phone":18007267864,"friend":null}'
    )
    assert (
        timon.model_dump_json() == '{"name":"Timon","SSN":123,"birthday":738892800.0,"phone":18002752273,"friend":234}'
    )


def test_custom_encode_fallback_basemodel():
    class MyExoticType:
        pass

    class Foo(BaseModel):
        x: MyExoticType

        @field_serializer('x')
        def serialize_x(self, _v: MyExoticType, _info):
            return 'exo'

        model_config = ConfigDict(arbitrary_types_allowed=True)

    class Bar(BaseModel):
        foo: Foo

    assert Bar(foo=Foo(x=MyExoticType())).model_dump_json() == '{"foo":{"x":"exo"}}'


def test_recursive(create_module):
    module = create_module(
        # language=Python
        """
from __future__ import annotations
from typing import Optional
from pydantic import BaseModel

class Model(BaseModel):
    value: int
    nested: Optional[Model] = None
"""
    )
    M = module.Model

    assert M(value=1, nested=M(value=2)).model_dump_json(exclude_none=True) == '{"value":1,"nested":{"value":2}}'


def test_resolve_ref_schema_recursive_model():
    class Model(BaseModel):
        mini_me: Union['Model', None]

        @classmethod
        def __get_pydantic_json_schema__(
            cls, core_schema: CoreSchema, handler: GetJsonSchemaHandler
        ) -> JsonSchemaValue:
            json_schema = super().__get_pydantic_json_schema__(core_schema, handler)
            json_schema = handler.resolve_ref_schema(json_schema)
            json_schema['examples'] = [{'foo': {'mini_me': None}}]
            return json_schema

    # insert_assert(Model.model_json_schema())
    assert Model.model_json_schema() == {
        '$defs': {
            'Model': {
                'examples': [{'foo': {'mini_me': None}}],
                'properties': {'mini_me': {'anyOf': [{'$ref': '#/$defs/Model'}, {'type': 'null'}]}},
                'required': ['mini_me'],
                'title': 'Model',
                'type': 'object',
            }
        },
        '$ref': '#/$defs/Model',
    }


def test_custom_json_encoder_config():
    class Model(BaseModel):
        x: timedelta
        y: Decimal
        z: date

        model_config = ConfigDict(
            json_encoders={timedelta: lambda v: f'{v.total_seconds():0.3f}s', Decimal: lambda v: 'a decimal'}
        )

    assert json.loads(Model(x=123, y=5, z='2032-06-01').model_dump_json()) == {
        'x': '123.000s',
        'y': 'a decimal',
        'z': '2032-06-01',
    }


def test_custom_iso_timedelta():
    class Model(BaseModel):
        x: timedelta
        model_config = ConfigDict(json_encoders={timedelta: lambda _: 'P0DT0H2M3.000000S'})

    m = Model(x=321)
    assert json.loads(m.model_dump_json()) == {'x': 'P0DT0H2M3.000000S'}


def test_json_encoders_config_simple_inheritance():
    """json_encoders is not "inheritable", this is different than v1 but much simpler"""

    class Parent(BaseModel):
        dt: datetime = datetime.now()
        timedt: timedelta = timedelta(hours=100)

        model_config = ConfigDict(json_encoders={timedelta: lambda _: 'parent_encoder'})

    class Child(Parent):
        model_config = ConfigDict(json_encoders={datetime: lambda _: 'child_encoder'})

    # insert_assert(Child().model_dump())
    assert json.loads(Child().model_dump_json()) == {'dt': 'child_encoder', 'timedt': 'P4DT4H'}


def test_custom_iso_timedelta_annotated():
    class Model(BaseModel):
        # the json_encoders config applies to the type but the annotation overrides it
        y: timedelta
        x: Annotated[timedelta, AfterValidator(lambda x: x), PlainSerializer(lambda _: 'P0DT0H1M2.000000S')]
        model_config = ConfigDict(json_encoders={timedelta: lambda _: 'P0DT0H2M3.000000S'})

    m = Model(x=321, y=456)
    assert json.loads(m.model_dump_json()) == {'x': 'P0DT0H1M2.000000S', 'y': 'P0DT0H2M3.000000S'}


def test_json_encoders_on_model() -> None:
    """Make sure that applying json_encoders to a BaseModel
    does not edit its schema in place.
    """

    class Model(BaseModel):
        x: int

    class Outer1(BaseModel):
        m: Model
        model_config = ConfigDict(json_encoders={Model: lambda x: 'encoded!'})

    class Outer2(BaseModel):
        m: Model

    class Outermost(BaseModel):
        inner: Outer1 | Outer2

    m = Outermost(inner=Outer1(m=Model(x=1)))
    # insert_assert(m.model_dump())
    assert json.loads(m.model_dump_json()) == {'inner': {'m': 'encoded!'}}

    m = Outermost(inner=Outer2(m=Model(x=1)))
    # insert_assert(m.model_dump())
    assert json.loads(m.model_dump_json()) == {'inner': {'m': {'x': 1}}}


def test_json_encoders_not_used_for_python_dumps() -> None:
    class Model(BaseModel):
        x: int
        model_config = ConfigDict(json_encoders={int: lambda x: 'encoded!'})

    m = Model(x=1)
    assert m.model_dump() == {'x': 1}
    assert m.model_dump_json() == '{"x":"encoded!"}'


def test_json_encoders_types() -> None:
    class MyEnum(Enum):
        A = 'a'
        B = 'b'

    class A(BaseModel):
        a: MyEnum
        b: list[int]
        c: Decimal
        model_config = ConfigDict(
            json_encoders={Enum: lambda val: val.name, list[int]: lambda val: 'list!', Decimal: lambda val: 'decimal!'}
        )

    m = A(a=MyEnum.A, b=[1, 2, 3], c=Decimal('0'))
    assert m.model_dump_json() == '{"a":"A","b":"list!","c":"decimal!"}'
    assert m.model_dump() == {'a': MyEnum.A, 'b': [1, 2, 3], 'c': Decimal('0')}


@pytest.mark.parametrize(
    'float_value,encoded_str',
    [
        (float('inf'), 'Infinity'),
        (float('-inf'), '-Infinity'),
        (float('nan'), 'NaN'),
    ],
)
def test_json_inf_nan_allow(float_value, encoded_str):
    class R(RootModel[float]):
        model_config = ConfigDict(ser_json_inf_nan='strings')

    r = R(float_value)
    r_encoded = f'"{encoded_str}"'
    assert r.model_dump_json() == r_encoded
    if math.isnan(float_value):
        assert math.isnan(R.model_validate_json(r_encoded).root)
    else:
        assert R.model_validate_json(r_encoded) == r

    class M(BaseModel):
        f: float
        model_config = R.model_config

    m = M(f=float_value)
    m_encoded = f'{{"f":{r_encoded}}}'
    assert m.model_dump_json() == m_encoded
    if math.isnan(float_value):
        assert math.isnan(M.model_validate_json(m_encoded).f)
    else:
        assert M.model_validate_json(m_encoded) == m


def test_json_bytes_base64_round_trip():
    class R(RootModel[bytes]):
        model_config = ConfigDict(ser_json_bytes='base64', val_json_bytes='base64')

    r = R(b'hello')
    r_encoded = '"aGVsbG8="'
    assert r.model_dump_json() == r_encoded
    assert R.model_validate_json(r_encoded) == r

    class M(BaseModel):
        key: bytes
        model_config = R.model_config

    m = M(key=b'hello')
    m_encoded = f'{{"key":{r_encoded}}}'
    assert m.model_dump_json() == m_encoded
    assert M.model_validate_json(m_encoded) == m


def test_json_bytes_hex_round_trip():
    class R(RootModel[bytes]):
        model_config = ConfigDict(ser_json_bytes='hex', val_json_bytes='hex')

    r = R(b'hello')
    r_encoded = '"68656c6c6f"'
    assert r.model_dump_json() == r_encoded
    assert R.model_validate_json(r_encoded) == r

    class M(BaseModel):
        key: bytes
        model_config = R.model_config

    m = M(key=b'hello')
    m_encoded = f'{{"key":{r_encoded}}}'
    assert m.model_dump_json() == m_encoded
    assert M.model_validate_json(m_encoded) == m


# Complete tests exist in pydantic-core:
def test_json_ensure_ascii() -> None:
    ta = TypeAdapter(str)

    assert ta.dump_json('à', ensure_ascii=True) == b'"\\u00e0"'

    class Model(BaseModel):
        f: str

    assert Model(f='à').model_dump_json(ensure_ascii=True) == '{"f":"\\u00e0"}'
