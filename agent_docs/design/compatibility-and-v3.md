# Compatibility and V3

`main` is V3, although the version still says 2.15. V2 fixes are backported from `main` with a label. The
[version policy](../../docs/version-policy.md) is the public promise. These records cover what it doesn't say.

## A V3 break is a correctness fix, or easy to opt back out of

**Current intent**, October 2026.

* **Why:** V1 to V2 was a hard migration. V3 removes what was deprecated and fixes behavior that was wrong. It isn't an API
  overhaul. "We can break this in V3" is not enough on its own.
* **In practice:** ship new behavior as an opt-in in a minor release first where you can, then change the default in a major.
* **Revisit if:** V3 is released.
* **Sources:** [roadmap post](https://pydantic.dev/articles/pydantic-validation-next-steps),
  [#10033](https://github.com/pydantic/pydantic/issues/10033).

## Wrong but released behavior is fixed in V3, not V2

**Current intent**, 2025 to 2026.

* **Why:** "it's a bug" doesn't settle it. The question is whether existing setups would change. Maintainers are stricter here
  than the version policy, which allows fixes that break reliance on undocumented behavior.
* **In practice:** search public code for the pattern. If people rely on it, keep it in V2 and label the issue `v3`.
* **When rewriting how a type is handled in V2,** keep its odd behavior and record the change you want in a V3 issue, as
  [#13505](https://github.com/pydantic/pydantic/pull/13505) did with [#13504](https://github.com/pydantic/pydantic/issues/13504).
* **Exception** *(inferred)*: a theoretical break has been accepted in a minor when no sensible code depends on it, and it was
  documented ([#13862](https://github.com/pydantic/pydantic/pull/13862),
  [#13506](https://github.com/pydantic/pydantic/pull/13506)).
* **Sources:** [#13755](https://github.com/pydantic/pydantic/pull/13755#issuecomment-5711233745),
  [#12079](https://github.com/pydantic/pydantic/issues/12079#issuecomment-3503021324),
  [#12573](https://github.com/pydantic/pydantic/pull/12573#issuecomment-3572183346).

## Don't warn during validation

**Current intent**, August and November 2026.

* **Why:** the data may be untrusted, so whoever sends it could flood the application with warnings.
* **In practice:** warn when a class is defined or a schema is built. If a change can only be detected while validating, make it in
  V3 without a deprecation period.
* **Sources:** [#13587](https://github.com/pydantic/pydantic/pull/13587#issuecomment-5190021246),
  [#14203](https://github.com/pydantic/pydantic/issues/14203#issuecomment-6912301781).

## An error's `type` is stable

**Rule**.

* **Why:** the version policy tells users to match on `type`. Replacing a generic `value_error` with something more specific looks
  like an improvement, but it breaks them.
* **In practice:** a new type for a new kind of failure is fine. A new type for an existing failure waits for V3.
* **Sources:** [#9020](https://github.com/pydantic/pydantic/issues/9020#issuecomment-1999591222),
  [#12807](https://github.com/pydantic/pydantic/issues/12807#issuecomment-3944177327).

## Can the text of an error change in a minor release?

**Open question**.

* The version policy says that `msg`, `ctx`, `loc` and `__repr__` can change.
* In practice, cosmetic changes were declined because users assert on the text in tests
  ([#7911](https://github.com/pydantic/pydantic/issues/7911#issuecomment-3446907302),
  [pydantic-core#1342](https://github.com/pydantic/pydantic-core/pull/1342#issuecomment-2189101449)).
* **Until it's decided:** don't reword errors for style. Fixing a message that is wrong or misleading is a different case, so ask.

## `_internal` can change, but look at who uses it

**Current intent**, August 2026.

* **Why:** private modules are widely imported anyway.
* **In practice:** search public code for the function. [#13643](https://github.com/pydantic/pydantic/pull/13643) refactored a private
  module and kept compatibility for the one method people used. The shim was removed for V3.

## Pydantic decides what a type accepts, not the Python version

**Current intent** *(inferred from two types)*, August 2026.

* **Why:** standard library parsers such as `base64` and `email.utils` change between Python versions, so the same Pydantic
  version would behave differently.
* **In practice:** V2 keeps the older behavior on newer Pythons. `Base64UrlEncoder` in `pydantic/types.py` does this for 3.15. For V3,
  the preference is a Rust implementation whose version Pydantic controls.
* **Sources:** [#13587](https://github.com/pydantic/pydantic/pull/13587#issuecomment-5190537146),
  [#13683](https://github.com/pydantic/pydantic/issues/13683).

## The typing specification decides what an annotation means

**Current intent**, 2024 to 2026.

* **In practice:** changes to match the specification go into V3. When the specification looks inconsistent, check whether it is
  about to change.
* **Looks like a bug, but isn't:** `@validate_call` silently drops extra arguments with `**kwargs: Unpack[SomeTypedDict]`. An open
  `TypedDict` may have extra items. Users mark it `closed=True` to reject them.
  [#14295](https://github.com/pydantic/pydantic/pull/14295#issuecomment-7407679458) set out to change this and was closed.
* **Sources:** [#11119](https://github.com/pydantic/pydantic/issues/11119),
  [#14158](https://github.com/pydantic/pydantic/pull/14158).

## Where V3 stands

As of 2026-12-24. "Wanted" means that at least one maintainer has said so publicly, not that it is scheduled.

| Change | Status |
| --- | --- |
| V1 compatibility and `pydantic.v1` removed | Done: [#14139](https://github.com/pydantic/pydantic/pull/14139), [#14156](https://github.com/pydantic/pydantic/pull/14156) |
| 2.x deprecations removed. `model_fields` is only on the class, and `Final` with a default is a field | Done: [#14158](https://github.com/pydantic/pydantic/pull/14158) |
| `create_model(__validators__=...)` removed | Done: [#14163](https://github.com/pydantic/pydantic/pull/14163) |
| `@validate_call` and `TypeAdapter(func)` use the `arguments-v3` schema. A list is no longer accepted as input | Done: [#14246](https://github.com/pydantic/pydantic/pull/14246) |
| Python 3.10 dropped | Done: [#14250](https://github.com/pydantic/pydantic/pull/14250) |
| `pydantic-core` becomes an internal module | Wanted, in the version policy |
| `serialize_by_alias` defaults to `True` | Wanted: [#8379](https://github.com/pydantic/pydantic/issues/8379) |
| Configuration follows the MRO | Wanted: [#9992](https://github.com/pydantic/pydantic/issues/9992) |
| `bytes` uses `contentEncoding` in JSON Schema | Wanted: [#13737](https://github.com/pydantic/pydantic/issues/13737) |
| Parametrized generic models become a `GenericAlias` | Wanted: [#13538](https://github.com/pydantic/pydantic/pull/13538#issuecomment-5120021338) |
| `populate_by_name` and `ser_json_timedelta` deprecated | Wanted, announced in their documentation |
| `Iterable[T]` validates eagerly | Wanted: [#9541](https://github.com/pydantic/pydantic/issues/9541#issuecomment-3319086961) |
| `Field(strict=True)` reaches the items of a container | Held for V3, design open: [#12319](https://github.com/pydantic/pydantic/issues/12319#issuecomment-4677994848) |
| `Literal` becomes laxer or stricter | Undecided: [#9991](https://github.com/pydantic/pydantic/issues/9991), [#14070](https://github.com/pydantic/pydantic/pull/14070) |
| Default `extra` for dataclasses and `TypedDict` | Undecided: [#12304](https://github.com/pydantic/pydantic/issues/12304) |

`json_encoders` stays in V3 and stays deprecated ([#14139](https://github.com/pydantic/pydantic/pull/14139)).

**Open question:** when should using a removed feature raise an error? `create_model(__validators__=...)` does. A nested
`class Config` is ignored, so its settings silently stop applying
([discussion](https://github.com/pydantic/pydantic/pull/14139#discussion_r4431229460)).
