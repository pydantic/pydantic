# `pydantic/_internal`

Nothing here is public API, but other packages do import from it. Read the [root guide](../../AGENTS.md) first.

## Where to look

| File | What it does |
| --- | --- |
| `_model_construction.py` | `ModelMetaclass`, namespace inspection, and completing a class once its annotations resolve |
| `_fields.py` | Collecting fields and merging `Field()` and `Annotated` metadata into `FieldInfo` |
| `_generate_schema.py` | `GenerateSchema`: turns a type into a core schema. `_Definitions` tracks references |
| `_known_annotated_metadata.py` | Applying constraints such as `Gt` or `MaxLen` to a core schema |
| `_typing_extra.py`, `_namespace_utils.py` | Evaluating annotations, and the namespaces used to do it |
| `_generics.py` | Parametrizing generic models, and the cache of parametrized classes |
| `_decorators.py` | Collecting validators, serializers and computed fields |
| `_mock_val_ser.py` | Stand-ins used until a class is fully built |

## What catches people out

* **A class can be incomplete.** With an unresolved forward reference or `defer_build=True`, the core schema, validator and
  serializer are mocks that try to rebuild on first use. Check changes with both.
* **Core schemas are mutable, and get mutated.** User hooks (`__get_pydantic_core_schema__`), annotations and the final
  cleaning step all edit them in place. Never share a schema object between two uses unless you copy it.
* **The same type can need different schemas.** Configuration, type variables and namespaces all affect the result, so a type
  alone isn't a safe cache key ([#14230](https://github.com/pydantic/pydantic/issues/14230) is an example).
* **Import time matters.** This code runs for every model an application defines.

## Current intent

The reasons and history are in the design records for [schema generation](../../agent_docs/design/schema-generation.md) and
[fields and configuration](../../agent_docs/design/fields-and-config.md). Read them before adding a cache, changing how annotations or
configuration are applied, or cleaning up something that looks odd.

* **Look types up rather than comparing them one by one.** `typing` objects have slow equality checks. Add new types to the
  existing handler tables ([#13573](https://github.com/pydantic/pydantic/pull/13573)).
* **Don't store data on classes Pydantic doesn't own**, such as a user's `TypedDict`
  ([discussion](https://github.com/pydantic/pydantic/pull/14222#issuecomment-6641852597)).
* **Don't guard against schema hooks patched directly onto standard library classes.** That isn't supported. Hooks on
  subclasses are ([review](https://github.com/pydantic/pydantic/pull/14141#discussion_r4444366490)).
