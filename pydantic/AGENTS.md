# `pydantic`: the public API

Read the [root guide](../AGENTS.md) first. These are things that the code doesn't tell you.

## Models, fields and configuration

* **Validation happens once, on the way in.** Defaults, existing instances, `model_copy()`, `model_construct()` and changes to mutable values are
  trusted. That is a choice, not a bug.
* **Classes are fixed once built.** Changing `model_config`, `model_fields` or a `FieldInfo` afterwards isn't supported, even where it works.
  Point users to `create_model()`. The special cases for `FieldInfo` mutation and subclassing exist for FastAPI and other libraries. Keep them,
  but don't build on them, nor on the private `_attributes_set`, which should go away.
* **Configuration belongs to the class that sets it.** Pydantic models and dataclasses never inherit it from a class that contains them. Standard
  library dataclasses and `TypedDict`s without their own do. Don't add global switches or environment variables: they would change other
  libraries' models.
* **Every public name on `BaseModel` can clash with a user's field,** and every attribute set per class costs memory across thousands of
  models. Change an existing method, or put it on the metaclass or in a function.
* **Pydantic dataclasses stay close to standard library ones.** Don't add model features to them for parity.
* **What validators and serializers receive** means the same for every kind of container. Don't add information that is only sometimes there.
* A `Field()` argument is meaningful only on a field (`alias`), also with `TypeAdapter` (`default`), or anywhere (`description`). Decide
  which one a new argument is.
* With `class C(A, B)`, fields prefer `A`, but configuration and private attributes prefer `B`. That is wrong and waits for V3. Don't copy it.
* If validation and serialization both need a new setting, the common case should need only one. Don't widen what an existing setting does.
* Use `MISSING` for "no value", since `PydanticUndefined` is internal. "Not set", `None` and empty are different, so test for the sentinel.

**A new configuration setting** goes in `config.py`, and in `ConfigWrapper` and `config_defaults` in `_internal/_config.py`. If core reads it,
add it to `_config_dict_to_core_config_key` and `CoreConfig` too, or it is silently ignored.

## Static typing

* If a type can't be expressed exactly, choose the looser one. Missing an error is better than rejecting valid code. Compare mypy and pyright.
* Prefer what `dataclass_transform` gives every type checker to more mypy plugin. But if a setting or `Field()` argument changes what
  `__init__()` accepts, update `mypy.py`: nothing fails if you forget.

## Serialization

* `polymorphic_serialization` is for serializing subclasses as themselves. `serialize_as_any` is literally "as `Any`" for every field.
  Don't make one behave like the other.
* Serializing any object that has a `__dict__` as if it were the declared model is legacy. Don't extend it.

## JSON Schema

* A schema describes the standard input of a type, not every value that lax mode converts. It must accept what Pydantic produces.
* Changing the output for a common type is disruptive even when the new schema is better, so it usually waits for V3. A valid schema that some tool can't handle isn't a bug.
* Don't add a `pattern` by default. Never generate one with lookarounds: many regex engines reject them.
* Users subclass `GenerateJsonSchema`. Keep calling its public methods, and prefer an override to a new option. If an option is widely needed, put
  it on the generation call and not in configuration.
* Fields with defaults aren't `required` in serialization mode on purpose. Requiring them made the two modes differ far more often.
