# `pydantic/_internal`: building classes and schemas

Read the [root guide](../../AGENTS.md) first. [Architecture](../../docs/internals/architecture.md) and
[Resolving annotations](../../docs/internals/resolving_annotations.md) explain the design. These are things that the code doesn't tell you.

* **This code runs for every model at import time.** Look types up in the handler tables, and keep the work linear as models grow and nest.
  `import pydantic` itself must stay cheap, so import heavy modules lazily.
* **`typing` and `typing_extensions` can hold different objects for the same name.** Never compare with `is typing.X`. Use `typing_inspection` or
  the helpers in `_typing_extra.py`.
* **A class can be incomplete.** With an unresolved reference or `defer_build=True`, its schema, validator and serializer are mocks that
  rebuild on first use. Rebuilding must stay thread-safe, so go through `model_rebuild()`.
* **Resolve a class's references where it was defined.** `model_rebuild()`, the rebuild on first use and `TypeAdapter` also use the caller's
  namespace, on purpose, and libraries depend on it. Don't look anywhere else.
* **Core schemas are mutable, and get mutated** by user hooks, annotations and cleaning. Copy one before using it twice.
* **A type isn't a safe cache key.** Configuration, namespaces and type variables change its schema. Several caches have failed on this, or
  because the key cost as much as the work. Make schemas safe to share before adding another. Caching incomplete generic models is just as risky.
* **Don't leave permanent changes on classes Pydantic doesn't own,** such as a user's `TypedDict`.
* **Handle a type together with its metadata.** Editing a finished schema causes ordering bugs and hides the inner schema from constraints. In our
  own annotations, start from `handler(source)`. Prefer a dedicated core schema to a stack of validator wrappers.
* **Don't guess how to build a subclass of a standard type.** Its constructor may differ, and it may already work as an arbitrary type or
  define `__get_pydantic_core_schema__()`. Check that before supporting a new type.
* **Don't make users write core schemas,** and don't expose `GenerateSchema`. Both are due to be replaced for users by a simpler API, but
  `__get_pydantic_core_schema__()` has to keep working.
* **JSON Schema logic belongs in `json_schema.py`.** Core schema metadata carries only the declared `CoreMetadata` keys.
* **Parametrized generic models** are subclasses today, and should become a `GenericAlias` in V3.
