# Recipes for common changes

Which files a change touches. Each recipe comes from merged pull requests, so read the example first. If the steps no longer match
the code, fix this file.

## Add a core schema type

Example: [#13824](https://github.com/pydantic/pydantic/pull/13824), which added `counter`.

**In `pydantic-core`:**

1. `python/pydantic_core/core_schema.py`: add the `TypedDict` and its function. Add the type to the `CoreSchema` union and to
   `CoreSchemaType`.
2. `src/validators/<type>.rs`: implement `BuildValidator` and `Validator`. In `src/validators/mod.rs`, add the module, a
   `CombinedValidator` variant and an entry in `validator_match!`.
3. `src/input/`: if it needs a new way to read input, add a method to the `Input` trait and implement it for Python, JSON and string input.
4. `src/serializers/type_serializers/<type>.rs`: implement the serializer and add it to `combined_serializer!` in
   `src/serializers/shared.rs`, including the match in its garbage collection code.
5. `src/serializers/ob_type.rs` and `src/serializers/infer.rs`: recognize the type at runtime, so it works under `Any`.
6. `src/schema_gather.rs`: if it contains other schemas, list them here. If you forget, their references aren't resolved.
7. `src/errors/types.rs`: add an error type if needed. See the next recipe.

**In `pydantic`:**

1. `_internal/_generate_schema.py`: add it to `_handlers`, and to `_generic_handlers` if it takes parameters.
2. `_internal/_known_annotated_metadata.py`: say which constraints it accepts.
3. `json_schema.py`: add a `<type>_schema()` method. The name comes from the core schema type.

**Tests and documentation:** `tests/types/test_<type>.py`, `tests/test_schema_functions.py` in core,
`docs/api/standard_library_types.md`, and `docs/plugins/conversion_table.py`.

**Check** that lax and strict mode, Python and JSON input, constraints, subclasses, `Any`, and JSON Schema in both modes all work.

## Add a validation error type

1. `pydantic-core/src/errors/types.rs`: add the variant and its message.
2. `pydantic-core/python/pydantic_core/core_schema.py`: add it to `ErrorType`.
3. `pydantic-core/tests/test_errors.py`: add an example. The test compares its list with every error in Rust.
4. `docs/errors/validation_errors.md`: add a section in alphabetical order with an example that prints the type. `tests/test_docs.py`
   checks both.

An existing failure can't change its type in a minor release
([why](design/compatibility-and-v3.md#an-errors-type-is-stable)).

For an error in how Pydantic is used, add the code to `PydanticErrorCodes` in `pydantic/errors.py` and a section to
`docs/errors/usage_errors.md`, in the same order.

## Add a configuration setting

Read [when a setting is justified](design/fields-and-config.md#a-new-validation-setting-needs-a-strong-case) first. Example:
[#12518](https://github.com/pydantic/pydantic/pull/12518), which added `polymorphic_serialization`.

1. `pydantic/config.py`: add the key to `ConfigDict` with documentation and its default.
2. `pydantic/_internal/_config.py`: add it to `ConfigWrapper` and `config_defaults`. If core reads it, also add it to
   `_config_dict_to_core_config_key`. A key missing from there is silently ignored by core.
3. `pydantic-core/python/pydantic_core/core_schema.py`: add it to `CoreConfig` if core reads it.
4. If it can also be a runtime argument, add it to the methods in `main.py`, `root_model.py` and `type_adapter.py`, and to the stubs in
   `pydantic_core/_pydantic_core/__init__.pyi`.
5. Test it on models, dataclasses, `TypedDict` and `TypeAdapter`, with nested types that have their own configuration.

## Change JSON Schema output

1. Read [json-schema.md](design/json-schema.md). Decide whether the change can go into V2.
2. Edit the method for that core schema type in `pydantic/json_schema.py`. Check both `validation` and `serialization` modes.
3. Expect to update schemas in many tests. Look at each difference, because it is what users will see.
4. Say in the pull request which schemas change, with a before and after.

## Remove deprecated functionality for V3

Example: [#14158](https://github.com/pydantic/pydantic/pull/14158).

1. Check that it has been deprecated in a released version, and that the warning said what to use.
2. Remove the code, its tests, its documentation, and any support in `pydantic/mypy.py`.
3. Say what happens to someone who still uses it. If their code would keep running with different behavior, raise that in the pull
   request.
