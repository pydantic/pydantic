import pydantic
from pydantic.json_schema import SkipJsonSchema


class R:
    pass


type Skip[X] = SkipJsonSchema[X]

ANN = Skip[R | None]


class Model(pydantic.BaseModel):
    model_config = pydantic.ConfigDict(arbitrary_types_allowed=True)
    label: str = ''
    a: ANN = None
    b: ANN = None


def test_shared_skip_json_schema_alias_omits_fields() -> None:
    schema = Model.model_json_schema()
    assert set(schema['properties']) == {'label'}
