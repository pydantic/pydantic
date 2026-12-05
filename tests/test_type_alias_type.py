import datetime
from collections.abc import Sequence
from dataclasses import dataclass
from typing import Annotated, Generic, Literal, NamedTuple, Optional, TypeVar, Union

import pytest
import typing_extensions
from annotated_types import MaxLen
from typing_extensions import TypeAliasType

from pydantic import (
    BaseModel,
    ConfigDict,
    PlainSerializer,
    PydanticUserError,
    TypeAdapter,
    ValidationError,
    WithJsonSchema,
    computed_field,
)
from pydantic.dataclasses import dataclass as pydantic_dataclass

T = TypeVar('T')

JsonType = TypeAliasType('JsonType', list['JsonType'] | dict[str, 'JsonType'] | str | int | float | bool | None)
RecursiveGenericAlias = TypeAliasType(
    'RecursiveGenericAlias', list[Union['RecursiveGenericAlias[T]', T]], type_params=(T,)
)
MyList = TypeAliasType('MyList', list[T], type_params=(T,))
# try mixing with implicit type aliases
ShortMyList = Annotated[MyList[T], MaxLen(1)]
ShortRecursiveGenericAlias = Annotated[RecursiveGenericAlias[T], MaxLen(1)]


def test_type_alias() -> None:
    t = TypeAdapter(MyList[int])

    assert t.validate_python(['1', '2']) == [1, 2]

    with pytest.raises(ValidationError) as exc_info:
        t.validate_python(['a'])
    assert exc_info.value.errors(include_url=False) == [
        {
            'type': 'int_parsing',
            'loc': (0,),
            'msg': 'Input should be a valid integer, unable to parse string as an integer',
            'input': 'a',
        }
    ]

    assert t.json_schema() == {'type': 'array', 'items': {'type': 'integer'}}


def test_recursive_type_alias() -> None:
    t = TypeAdapter(JsonType)

    assert t.validate_python({'a': [True, [{'b': None}]]}) == {'a': [True, [{'b': None}]]}

    with pytest.raises(ValidationError) as exc_info:
        t.validate_python({'a': datetime.date(year=1992, month=12, day=11)})
    assert exc_info.value.errors(include_url=False) == [
        {
            'type': 'list_type',
            'loc': ('list[nullable[union[list[...],dict[str,...],str,int,float,bool]]]',),
            'msg': 'Input should be a valid list',
            'input': {'a': datetime.date(1992, 12, 11)},
        },
        {
            'type': 'list_type',
            'loc': ('dict[str,...]', 'a', 'list[nullable[union[list[...],dict[str,...],str,int,float,bool]]]'),
            'msg': 'Input should be a valid list',
            'input': datetime.date(1992, 12, 11),
        },
        {
            'type': 'dict_type',
            'loc': ('dict[str,...]', 'a', 'dict[str,...]'),
            'msg': 'Input should be a valid dictionary',
            'input': datetime.date(1992, 12, 11),
        },
        {
            'type': 'string_type',
            'loc': ('dict[str,...]', 'a', 'str'),
            'msg': 'Input should be a valid string',
            'input': datetime.date(1992, 12, 11),
        },
        {
            'type': 'int_type',
            'loc': ('dict[str,...]', 'a', 'int'),
            'msg': 'Input should be a valid integer',
            'input': datetime.date(1992, 12, 11),
        },
        {
            'type': 'float_type',
            'loc': ('dict[str,...]', 'a', 'float'),
            'msg': 'Input should be a valid number',
            'input': datetime.date(1992, 12, 11),
        },
        {
            'type': 'bool_type',
            'loc': ('dict[str,...]', 'a', 'bool'),
            'msg': 'Input should be a valid boolean',
            'input': datetime.date(1992, 12, 11),
        },
        {
            'type': 'string_type',
            'loc': ('str',),
            'msg': 'Input should be a valid string',
            'input': {'a': datetime.date(1992, 12, 11)},
        },
        {
            'type': 'int_type',
            'loc': ('int',),
            'msg': 'Input should be a valid integer',
            'input': {'a': datetime.date(1992, 12, 11)},
        },
        {
            'type': 'float_type',
            'loc': ('float',),
            'msg': 'Input should be a valid number',
            'input': {'a': datetime.date(1992, 12, 11)},
        },
        {
            'type': 'bool_type',
            'loc': ('bool',),
            'msg': 'Input should be a valid boolean',
            'input': {'a': datetime.date(1992, 12, 11)},
        },
    ]

    assert t.json_schema() == {
        '$ref': '#/$defs/JsonType',
        '$defs': {
            'JsonType': {
                'anyOf': [
                    {'type': 'array', 'items': {'$ref': '#/$defs/JsonType'}},
                    {'type': 'object', 'additionalProperties': {'$ref': '#/$defs/JsonType'}},
                    {'type': 'string'},
                    {'type': 'integer'},
                    {'type': 'number'},
                    {'type': 'boolean'},
                    {'type': 'null'},
                ]
            }
        },
    }


def test_recursive_type_alias_name():
    T = TypeVar('T')

    @dataclass
    class MyGeneric(Generic[T]):
        field: T

    MyRecursiveType = TypeAliasType('MyRecursiveType', MyGeneric['MyRecursiveType'] | int)
    json_schema = TypeAdapter(MyRecursiveType).json_schema()
    assert sorted(json_schema['$defs'].keys()) == ['MyGeneric_MyRecursiveType_', 'MyRecursiveType']


def test_type_alias_annotated() -> None:
    t = TypeAdapter(ShortMyList[int])

    assert t.validate_python(['1']) == [1]

    with pytest.raises(ValidationError) as exc_info:
        t.validate_python([1, 2])
    assert exc_info.value.errors(include_url=False) == [
        {
            'type': 'too_long',
            'loc': (),
            'msg': 'List should have at most 1 item after validation, not 2',
            'input': [1, 2],
            'ctx': {'field_type': 'List', 'max_length': 1, 'actual_length': 2},
        }
    ]

    assert t.json_schema() == {'type': 'array', 'items': {'type': 'integer'}, 'maxItems': 1}


def test_type_alias_annotated_defs() -> None:
    # force use of refs by referencing the schema in multiple places
    t = TypeAdapter(tuple[ShortMyList[int], ShortMyList[int]])

    assert t.validate_python((['1'], ['2'])) == ([1], [2])

    with pytest.raises(ValidationError) as exc_info:
        t.validate_python(([1, 2], [1, 2]))
    assert exc_info.value.errors(include_url=False) == [
        {
            'type': 'too_long',
            'loc': (0,),
            'msg': 'List should have at most 1 item after validation, not 2',
            'input': [1, 2],
            'ctx': {'field_type': 'List', 'max_length': 1, 'actual_length': 2},
        },
        {
            'type': 'too_long',
            'loc': (1,),
            'msg': 'List should have at most 1 item after validation, not 2',
            'input': [1, 2],
            'ctx': {'field_type': 'List', 'max_length': 1, 'actual_length': 2},
        },
    ]

    assert t.json_schema() == {
        'type': 'array',
        'minItems': 2,
        'prefixItems': [
            {'$ref': '#/$defs/MyList_int__MaxLen_max_length_1_'},
            {'$ref': '#/$defs/MyList_int__MaxLen_max_length_1_'},
        ],
        'maxItems': 2,
        '$defs': {'MyList_int__MaxLen_max_length_1_': {'type': 'array', 'items': {'type': 'integer'}, 'maxItems': 1}},
    }


def test_recursive_generic_type_alias() -> None:
    t = TypeAdapter(RecursiveGenericAlias[int])

    assert t.validate_python([[['1']]]) == [[[1]]]

    with pytest.raises(ValidationError) as exc_info:
        t.validate_python([[['a']]])
    assert exc_info.value.errors(include_url=False) == [
        {
            'type': 'list_type',
            'loc': (0, 'list[union[...,int]]', 0, 'list[union[...,int]]', 0, 'list[union[...,int]]'),
            'msg': 'Input should be a valid list',
            'input': 'a',
        },
        {
            'type': 'int_parsing',
            'loc': (0, 'list[union[...,int]]', 0, 'list[union[...,int]]', 0, 'int'),
            'msg': 'Input should be a valid integer, unable to parse string as an integer',
            'input': 'a',
        },
        {
            'type': 'int_type',
            'loc': (0, 'list[union[...,int]]', 0, 'int'),
            'msg': 'Input should be a valid integer',
            'input': ['a'],
        },
        {'type': 'int_type', 'loc': (0, 'int'), 'msg': 'Input should be a valid integer', 'input': [['a']]},
    ]

    assert t.json_schema() == {
        '$ref': '#/$defs/RecursiveGenericAlias_int_',
        '$defs': {
            'RecursiveGenericAlias_int_': {
                'type': 'array',
                'items': {'anyOf': [{'$ref': '#/$defs/RecursiveGenericAlias_int_'}, {'type': 'integer'}]},
            }
        },
    }


def test_recursive_generic_type_alias_annotated() -> None:
    t = TypeAdapter(ShortRecursiveGenericAlias[int])

    assert t.validate_python([[]]) == [[]]

    with pytest.raises(ValidationError) as exc_info:
        t.validate_python([[], []])
    assert exc_info.value.errors(include_url=False) == [
        {
            'type': 'too_long',
            'loc': (),
            'msg': 'List should have at most 1 item after validation, not 2',
            'input': [[], []],
            'ctx': {'field_type': 'List', 'max_length': 1, 'actual_length': 2},
        }
    ]

    # insert_assert(t.json_schema())
    assert t.json_schema() == {
        'type': 'array',
        'items': {'anyOf': [{'$ref': '#/$defs/RecursiveGenericAlias_int_'}, {'type': 'integer'}]},
        'maxItems': 1,
        '$defs': {
            'RecursiveGenericAlias_int_': {
                'type': 'array',
                'items': {'anyOf': [{'$ref': '#/$defs/RecursiveGenericAlias_int_'}, {'type': 'integer'}]},
            }
        },
    }


def test_recursive_generic_type_alias_annotated_defs() -> None:
    # force use of refs by referencing the schema in multiple places
    t = TypeAdapter(tuple[ShortRecursiveGenericAlias[int], ShortRecursiveGenericAlias[int]])

    assert t.validate_python(([[]], [[]])) == ([[]], [[]])

    with pytest.raises(ValidationError) as exc_info:
        t.validate_python(([[], []], [[]]))
    assert exc_info.value.errors(include_url=False) == [
        {
            'type': 'too_long',
            'loc': (0,),
            'msg': 'List should have at most 1 item after validation, not 2',
            'input': [[], []],
            'ctx': {'field_type': 'List', 'max_length': 1, 'actual_length': 2},
        }
    ]

    # insert_assert(t.json_schema())
    assert t.json_schema() == {
        'type': 'array',
        'minItems': 2,
        'prefixItems': [
            {'$ref': '#/$defs/RecursiveGenericAlias_int__MaxLen_max_length_1_'},
            {'$ref': '#/$defs/RecursiveGenericAlias_int__MaxLen_max_length_1_'},
        ],
        'maxItems': 2,
        '$defs': {
            'RecursiveGenericAlias_int_': {
                'type': 'array',
                'items': {'anyOf': [{'$ref': '#/$defs/RecursiveGenericAlias_int_'}, {'type': 'integer'}]},
            },
            'RecursiveGenericAlias_int__MaxLen_max_length_1_': {
                'type': 'array',
                'items': {'anyOf': [{'$ref': '#/$defs/RecursiveGenericAlias_int_'}, {'type': 'integer'}]},
                'maxItems': 1,
            },
        },
    }


def test_nested_generic_type_alias_type() -> None:
    class MyModel(BaseModel):
        field_1: MyList[bool]
        field_2: MyList[str]

    MyModel(field_1=[True], field_2=['abc'])

    assert MyModel.model_json_schema() == {
        '$defs': {
            'MyList_bool_': {'items': {'type': 'boolean'}, 'type': 'array'},
            'MyList_str_': {'items': {'type': 'string'}, 'type': 'array'},
        },
        'properties': {'field_1': {'$ref': '#/$defs/MyList_bool_'}, 'field_2': {'$ref': '#/$defs/MyList_str_'}},
        'required': ['field_1', 'field_2'],
        'title': 'MyModel',
        'type': 'object',
    }


def test_non_specified_generic_type_alias_type() -> None:
    assert TypeAdapter(MyList).json_schema() == {'items': {}, 'type': 'array'}


def test_redefined_type_alias():
    MyType = TypeAliasType('MyType', str)

    class MyInnerModel(BaseModel):
        x: MyType

    MyType = TypeAliasType('MyType', int)

    class MyOuterModel(BaseModel):
        inner: MyInnerModel
        y: MyType

    data = {'inner': {'x': 'hello'}, 'y': 1}
    assert MyOuterModel.model_validate(data).model_dump() == data


def test_type_alias_to_type_with_ref():
    class Div(BaseModel):
        type: Literal['Div'] = 'Div'
        components: list['AnyComponent']

    AnyComponent = TypeAliasType('AnyComponent', Div)

    adapter = TypeAdapter(AnyComponent)
    adapter.validate_python({'type': 'Div', 'components': [{'type': 'Div', 'components': []}]})
    with pytest.raises(ValidationError) as exc_info:
        adapter.validate_python({'type': 'Div', 'components': [{'type': 'NotDiv', 'components': []}]})
    assert exc_info.value.errors(include_url=False) == [
        {
            'ctx': {'expected': "'Div'"},
            'input': 'NotDiv',
            'loc': ('components', 0, 'type'),
            'msg': "Input should be 'Div'",
            'type': 'literal_error',
        }
    ]


def test_intermediate_type_aliases() -> None:
    # https://github.com/pydantic/pydantic/issues/8984
    MySeq = TypeAliasType('MySeq', Sequence[T], type_params=(T,))
    MyIntSeq = TypeAliasType('MyIntSeq', MySeq[int])

    class MyModel(BaseModel):
        my_int_seq: MyIntSeq

    assert MyModel(my_int_seq=range(1, 4)).my_int_seq == [1, 2, 3]

    assert MyModel.model_json_schema() == {
        '$defs': {'MyIntSeq': {'items': {'type': 'integer'}, 'type': 'array'}},
        'properties': {'my_int_seq': {'$ref': '#/$defs/MyIntSeq'}},
        'required': ['my_int_seq'],
        'title': 'MyModel',
        'type': 'object',
    }


def test_intermediate_type_aliases_json_type() -> None:
    JSON = TypeAliasType('JSON', Union[str, int, bool, 'JSONSeq', 'JSONObj', None])
    JSONObj = TypeAliasType('JSONObj', dict[str, JSON])
    JSONSeq = TypeAliasType('JSONSeq', list[JSON])
    MyJSONAlias1 = TypeAliasType('MyJSONAlias1', JSON)
    MyJSONAlias2 = TypeAliasType('MyJSONAlias2', MyJSONAlias1)
    JSONs = TypeAliasType('JSONs', list[MyJSONAlias2])

    adapter = TypeAdapter(JSONs)

    assert adapter.validate_python([{'a': 1}, 2, '3', [4, 5], True, None]) == [{'a': 1}, 2, '3', [4, 5], True, None]


def test_intermediate_type_aliases_chain() -> None:
    A = TypeAliasType('A', int)
    B = TypeAliasType('B', A)
    C = TypeAliasType('C', B)
    D = TypeAliasType('D', C)
    E = TypeAliasType('E', D)

    TypeAdapter(E)


def test_circular_type_aliases() -> None:
    A = TypeAliasType('A', 'C')
    B = TypeAliasType('B', A)
    C = TypeAliasType('C', B)

    with pytest.raises(
        PydanticUserError,
        check=lambda e: e.code == 'circular-reference-schema' and e.message.startswith('tests.test_type_alias_type.C'),
    ):

        class MyModel(BaseModel):
            a: C


def test_type_alias_to_recursive_model() -> None:
    """https://github.com/pydantic/pydantic/issues/13272"""

    Alias = TypeAliasType('Alias', 'Model')

    class Model(BaseModel):
        f: Alias | None = None

    Model.model_rebuild()

    node = Model.model_validate({'f': {'f': {'f': None}}})
    assert node.f.f.f is None


def test_type_alias_type_with_serialization() -> None:
    """Regression test for https://github.com/pydantic/pydantic/issues/11642.

    The issue lied in the definition resolving logic, which wasn't taking
    possible metadata or serialization attached to a `'definition-ref'` schema.

    In this example, the core schema for `B` — before schema cleaning — will look like:

    ```python
    {
        'type': 'definition-ref',
        'schema_ref': '__main__.A',
        'serialization': {...},
        'ref': '__main__.B',
    }
    ```

    and the "main"/"top-level" core schema is a `'definition-ref'` schema pointing to
    this `__main__.B` core schema.

    In schema cleaning, when resolving this top-level core schema, we are recursively
    unpack `'definition-ref'` schemas (and will end up with the actual schema for `__main__.A`),
    without taking into account the fact that the schema of `B` had a `serialization` key!
    """

    A = TypeAliasType('A', int)
    B = TypeAliasType('B', Annotated[A, PlainSerializer(lambda v: 3)])

    ta = TypeAdapter(B)

    assert ta.dump_python(1) == 3


@pytest.mark.skip_json_schema_validation(reason='Extra info added.')
def test_type_alias_type_with_metadata() -> None:
    """Same as `test_type_alias_type_with_serialization()` but with JSON Metadata."""

    A = TypeAliasType('A', int)
    B = TypeAliasType('B', Annotated[A, WithJsonSchema({'type': 'int', 'extra': 1})])

    ta = TypeAdapter(B)
    assert ta.json_schema() == {'type': 'int', 'extra': 1}


def test_generic_type_alias_type_param_defaults() -> None:
    """https://github.com/pydantic/pydantic/issues/14310"""

    A = typing_extensions.TypeVar('A')
    B = typing_extensions.TypeVar('B', default=int)
    C = typing_extensions.TypeVar('C', default=A)

    Alias = TypeAliasType('Alias', tuple[A, B, C], type_params=(A, B, C))

    assert TypeAdapter(Alias[str]).validate_python(('a', '1', 'b')) == ('a', 1, 'b')
    assert TypeAdapter(Alias[str, str]).validate_python(('a', 'b', 'c')) == ('a', 'b', 'c')

    with pytest.raises(ValidationError):
        # `C` defaults to `A`, which is parameterized with `str`:
        TypeAdapter(Alias[str]).validate_python(('a', 1, 1))


def test_bare_generic_type_alias_and_model_json_schema_defaults() -> None:
    """https://github.com/pydantic/pydantic/issues/14425"""

    T_b = typing_extensions.TypeVar('T_b', default=int)
    T_n = typing_extensions.TypeVar('T_n', default=int)
    T_m = typing_extensions.TypeVar('T_m', default=str)

    B = TypeAliasType('B', list[T_b], type_params=(T_b,))
    N = TypeAliasType('N', list[B[T_n]], type_params=(T_n,))
    M = TypeAliasType('M', list[B[T_m]], type_params=(T_m,))

    class X(BaseModel):
        a: N
        b: M

    schema = X.model_json_schema()
    assert set(schema['$defs']) == {'B_int_', 'B_str_', 'M', 'N'}
    assert X.model_validate({'a': [[1]], 'b': [['x']]}).model_dump() == {'a': [[1]], 'b': [['x']]}
    assert TypeAdapter(N).json_schema() == TypeAdapter(N[int]).json_schema()
    assert set(TypeAdapter(N).json_schema()['$defs']) == {'B_int_'}

    class G(BaseModel, Generic[T_n]):
        x: B[T_n]

    assert set(G.model_json_schema()['$defs']) == {'B_int_'}
    assert set(G[int].model_json_schema()['$defs']) == {'B_int_'}
    assert set(G[str].model_json_schema()['$defs']) == {'B_str_'}
    assert G.model_fields['x'].annotation == B[T_n]


def test_bare_generic_chained_and_mixed_typevar_defaults_json_schema() -> None:
    """Verify chained and mixed TypeVar defaults on bare aliases, TypedDict, NamedTuple, and dataclasses."""

    A = typing_extensions.TypeVar('A', default=int)
    C = typing_extensions.TypeVar('C', default=A)
    U = typing_extensions.TypeVar('U')

    B = TypeAliasType('B', list[A], type_params=(A,))
    Chained = TypeAliasType('Chained', tuple[B[A], B[C]], type_params=(A, C))
    Mixed = TypeAliasType('Mixed', tuple[U, B[A]], type_params=(U, A))

    assert set(TypeAdapter(Chained).json_schema()['$defs']) == {'B_int_'}
    assert set(TypeAdapter(Mixed).json_schema()['$defs']) == {'B_int_'}

    class TD(typing_extensions.TypedDict, Generic[A]):
        x: B[A]

    assert set(TypeAdapter(TD).json_schema()['$defs']) == {'B_int_'}
    assert set(TypeAdapter(TD[str]).json_schema()['$defs']) == {'B_str_'}

    class NT(NamedTuple, Generic[A]):
        x: B[A]

    assert set(TypeAdapter(NT).json_schema()['$defs']) == {'B_int_'}
    assert set(TypeAdapter(NT[str]).json_schema()['$defs']) == {'B_str_'}

    @dataclass
    class StdDC(Generic[A]):
        x: B[A]

    assert set(TypeAdapter(StdDC).json_schema()['$defs']) == {'B_int_'}
    assert set(TypeAdapter(StdDC[str]).json_schema()['$defs']) == {'B_str_'}

    @pydantic_dataclass
    class PydDC(Generic[A]):
        x: B[A]

    assert set(TypeAdapter(PydDC).json_schema()['$defs']) == {'B_int_'}
    assert set(TypeAdapter(PydDC[str]).json_schema()['$defs']) == {'B_str_'}
    assert PydDC.__pydantic_fields__['x'].annotation == B[A]

    # Incomplete `@pydantic.dataclass` (forward ref) must not mutate complete fields on rebuild:
    @pydantic_dataclass
    class DeferredPydDC(Generic[A]):
        x: B[A]
        other: 'DeferredTarget | None' = None

    class DeferredTarget(BaseModel):
        y: int

    assert set(TypeAdapter(DeferredPydDC).json_schema()['$defs']) == {'B_int_', 'DeferredTarget'}
    assert DeferredPydDC.__pydantic_fields__['x'].annotation == B[A]


def test_bare_generic_model_edge_cases_with_typevar_defaults() -> None:
    """Verify self-referential, shared-TypeVar, partial, extra, computed_field, and TypeVarTuple bare generics."""

    T = typing_extensions.TypeVar('T', default=int)
    U = typing_extensions.TypeVar('U', default=str)
    B = TypeAliasType('B', list[T], type_params=(T,))

    # Self-referential bare generic model must keep `Node` identity (not promote to `Node[int]`):
    class Node(BaseModel, Generic[T]):
        value: T
        child: Optional['Node'] = None

    Node.model_rebuild()
    node = Node(value=1, child=Node(value=2))
    assert node.value == 1 and node.child is not None and node.child.value == 2
    assert set(Node.model_json_schema().get('$defs', {})) == {'Node'}

    # Shared TypeVar across bare generic models must preserve `Inner` identity:
    class Inner(BaseModel, Generic[T]):
        x: T

    class Outer(BaseModel, Generic[T]):
        inner: Inner

    outer = Outer(inner=Inner(x=1))
    assert isinstance(outer.inner, Inner) and type(outer.inner) is Inner

    # Partially parameterized generic model with remaining defaulted TypeVar:
    class Pair(BaseModel, Generic[T, U]):
        first: T
        second: B[U]

    Partial = Pair[float, U]
    assert set(Partial.model_json_schema()['$defs']) == {'B_str_'}
    assert set(Partial[bool].model_json_schema()['$defs']) == {'B_bool_'}

    # `extra='allow'` with typed `__pydantic_extra__` and `@computed_field`:
    class WithExtraAndComputed(BaseModel, Generic[T]):
        model_config = ConfigDict(extra='allow')
        __pydantic_extra__: dict[str, B[T]]  # type: ignore[assignment]
        x: T

        @computed_field
        @property
        def items(self) -> B[T]:
            return [self.x]

    assert set(WithExtraAndComputed.model_json_schema()['$defs']) == {'B_int_'}
    assert set(WithExtraAndComputed.model_json_schema(mode='serialization')['$defs']) == {'B_int_'}
    assert set(WithExtraAndComputed[str].model_json_schema(mode='serialization')['$defs']) == {'B_str_'}

    # `TypeVarTuple` with default is ignored by `get_typevar_defaults_map` (does not crash):
    Ts = typing_extensions.TypeVarTuple('Ts', default=typing_extensions.Unpack[tuple[int, str]])
    AliasWithTs = TypeAliasType('AliasWithTs', list[B[T]], type_params=(T, Ts))
    assert set(TypeAdapter(AliasWithTs).json_schema()['$defs']) == {'B_int_'}
