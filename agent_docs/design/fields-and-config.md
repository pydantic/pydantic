# Fields and configuration

## `FieldInfo` should be treated as immutable

**Current intent**, October 2025.

* **Why:** changing one only works because `_attributes_set` tracks what was set. FastAPI depends on mutation and on subclassing, so
  there are deliberate special cases for both.
* **In practice:** don't build on either, and don't remove the special cases. They look like mistakes: `@final` on a class that has
  subclasses, "HACK" comments in `fields.py`, and a skipped warning in `_apply_single_annotation()`. Breaking mutation in 2.12 had
  to be undone in 2.12.3.
* **Sources:** [#12374](https://github.com/pydantic/pydantic/issues/12374#issuecomment-3396834192) and
  [the follow-up](https://github.com/pydantic/pydantic/issues/12374#issuecomment-3408321876).

## Keep the `BaseModel` namespace small

**Current intent**, 2025 to 2026.

* **Why:** every public name can clash with a user's field, and every attribute set per class costs memory across thousands of models.
  This is why `model_fields` moved to the metaclass in V3.
* **In practice:** change an existing method before adding a new one. Look for somewhere else to put per-class data.
* **Sources:** [#11309](https://github.com/pydantic/pydantic/issues/11309#issuecomment-2604221228),
  [#13783](https://github.com/pydantic/pydantic/issues/13783#issuecomment-5838701492),
  [#12079](https://github.com/pydantic/pydantic/issues/12079#issuecomment-3510177047).

## A new validation setting needs a strong case

**Current intent**, April 2025.

* **Why:** each setting multiplies the combinations to support and test. Suggest a validator first.
* **In practice, this isn't absolute:** 2.12 added `val_temporal_unit` and `ser_json_temporal`. If validation and serialization
  both need a setting, make the common case need only one.
* **Sources:** [#11504](https://github.com/pydantic/pydantic/pull/11504#issuecomment-2768614934),
  [#10949](https://github.com/pydantic/pydantic/pull/10949#discussion_r1856832980).

## Multiple inheritance merges in two different orders

**Current intent**, a known inconsistency to fix in V3.

* **Today:** with `class C(A, B)`, fields prefer `A` as Python does. Configuration and private attributes prefer `B`.
* **In practice:** don't copy the loops in `ConfigWrapper.for_model()` or `ModelMetaclass._collect_bases_data()` as a pattern. Don't fix
  them in V2.
* **Not decided:** whether the fix also covers private attributes ([#11700](https://github.com/pydantic/pydantic/issues/11700)) and
  fields that a base only inherits ([#13678](https://github.com/pydantic/pydantic/issues/13678)).
* **Source:** [#9992](https://github.com/pydantic/pydantic/issues/9992).

## Changing `model_config` after the class exists isn't supported

**Current intent**, October 2025.

* **Why:** Python reads some settings live, and core fixes others when the class is built. So it works for some settings only.
* **In practice** *(inferred)*: don't add cache invalidation or tests to make it work.
* **Source:** [#12372](https://github.com/pydantic/pydantic/issues/12372).

## Should configuration work the same on every container?

**Open question**.

* Models merge configuration from their bases. Dataclasses don't.
* The current maintainers lean towards one behavior ([#7271](https://github.com/pydantic/pydantic/issues/7271#issuecomment-1697422523),
  [#13486](https://github.com/pydantic/pydantic/issues/13486#issuecomment-5207138764)), but the default for `extra` is undecided
  ([#12304](https://github.com/pydantic/pydantic/issues/12304)).

## `PydanticUndefined` is internal

**Current intent**, 2025.

* **In practice:** use `MISSING` for "no value". Passing `PydanticUndefined` to a model happens to trigger a default, but that is a leak.
* **Sources:** [#11288](https://github.com/pydantic/pydantic/issues/11288#issuecomment-2602105045),
  [#11995](https://github.com/pydantic/pydantic/issues/11995#issuecomment-3121731670).

## `model_copy(update=...)` mishandles private attributes

**Current intent**: the fix waits for V3. August 2025.

* **Today:** with `extra='allow'`, updating `_private` puts the new value in `__pydantic_extra__` and leaves the attribute alone.
* **Why it waits:** users may rely on it. Two pull requests have tried to fix it.
* **Source:** [#12117](https://github.com/pydantic/pydantic/pull/12117#pullrequestreview-3121174464).
