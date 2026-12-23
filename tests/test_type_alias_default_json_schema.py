from pydantic import BaseModel, TypeAdapter


type B[T = int] = list[T]
type N[T = int] = list[B[T]]
type M[T = str] = list[B[T]]


class X(BaseModel):
    a: N
    b: M


class G[T = int](BaseModel):
    x: B[T]


def test_type_alias_defaults_used_in_json_schema_defs() -> None:
    assert set(X.model_json_schema()['$defs']) == {
        'M',
        'N',
        'B_int_',
        'B_str_',
    }


def test_bare_type_alias_uses_default_argument() -> None:
    schema = TypeAdapter(N).json_schema()
    assert set(schema['$defs']) == {'B_int_'}
    assert schema['items'] == {'$ref': '#/$defs/B_int_'}


def test_bare_generic_model_uses_default_argument() -> None:
    schema = G.model_json_schema()
    assert set(schema['$defs']) == {'B_int_'}
