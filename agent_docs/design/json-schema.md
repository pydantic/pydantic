# JSON Schema

Covers `pydantic/json_schema.py`.

## Changing the schema of a common type is disruptive

**Current intent**, August and September 2026.

* **Why:** users store, compare and validate with these schemas. A more correct schema still breaks their tests. The version policy
  only mentions the format of references, so it doesn't warn you.
* **In practice:** for a type as common as `bytes`, the change waits for V3. Narrow fixes have been backported.
* **Not decided:** where the line is. [#13672](https://github.com/pydantic/pydantic/pull/13672) suggests a policy such as no changes between
  minor releases. Ask before labelling a schema change for backport.
* **Sources:** [#12841](https://github.com/pydantic/pydantic/pull/12841#issuecomment-5457391937),
  [#8888](https://github.com/pydantic/pydantic/issues/8888#issuecomment-5744902874).

## Don't add a `pattern` by default

**Current intent**, 2026.

* **Why:** 2.12 added one for `Decimal`. It rejected some of Pydantic's own output, and each correction changed everybody's schema.
* **In practice:** make it opt-in, as `build_decimal_pattern()` is. Patterns that a user writes are always emitted.
* **Sources:** [#13672](https://github.com/pydantic/pydantic/pull/13672),
  [#13360](https://github.com/pydantic/pydantic/issues/13360#issuecomment-4829746093).

## Too loose is better than too strict

**Current intent** *(inferred)*, 2026.

* **In practice:** a schema that rejects a value Pydantic accepts or produces is a bug. One that accepts slightly too much is low
  priority.
* **Sources:** [#14621](https://github.com/pydantic/pydantic/pull/14621),
  [#13672](https://github.com/pydantic/pydantic/pull/13672#discussion_r3795004804).

## Keep calling the methods that users override

**Rule** *(inferred, needs confirming)*, October 2026.

* **Why:** subclassing `GenerateJsonSchema` is a documented extension point. A change that skipped `generate_definitions()` silently
  disabled users' overrides and was reverted.
* **Consequence:** `TypeAdapter.json_schemas()` doesn't apply each adapter's configuration. That is a known limitation.
* **Sources:** [#13950](https://github.com/pydantic/pydantic/issues/13950), [#13951](https://github.com/pydantic/pydantic/pull/13951).

## Definitions need a broader rework

**Current intent**, October 2026.

* **Why:** definitions are generated in the root mode, before any class's configuration is known. A fix for one case misses others with
  the same cause, such as type aliases.
* **In practice:** don't patch single combinations of mode and configuration.
* **Sources:** [#13980](https://github.com/pydantic/pydantic/pull/13980#discussion_r4242672341),
  [#12057](https://github.com/pydantic/pydantic/issues/12057).

## Fields with defaults aren't `required` when serializing

**History**, December 2023.

* **Looks wrong:** the output always contains them.
* **Why:** requiring them was tried and reverted. Validation and serialization schemas then differed far more often, which gave OpenAPI
  users two versions of many models. It would also be wrong with `exclude_defaults`.
* **Opt-in:** `json_schema_serialization_defaults_required`.
* **Source:** [#8413](https://github.com/pydantic/pydantic/issues/8413#issuecomment-1864737517).

## Serialization schemas use aliases, and the output doesn't

**Current intent**: the mismatch is fixed by changing the default. September 2026.

* **Today:** the serialization schema has aliases as property names, but `model_dump()` uses field names by default.
* **In practice:** don't fix the schema alone. `serialize_by_alias` is expected to default to `True` in V3, which would change it back.
* **Source:** [#13755](https://github.com/pydantic/pydantic/pull/13755#issuecomment-5711233745).
