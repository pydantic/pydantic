# Validation and serialization

Mostly covers `pydantic-core`.

## Validators don't know what kind of input they have

**Current intent**, November 2026.

* **Why:** the `Input` trait exists so that one validator works for Python, JSON and string input.
* **In practice:** if JSON can do something faster, put it in that input type's own method.
* **Source:** [#14339](https://github.com/pydantic/pydantic/pull/14339#discussion_r4678089220).

## JSON objects are iterated, Python objects are looked up

**Current intent**, February 2025.

* **Why:** a JSON object is cheaper to parse if it doesn't support fast lookup. Iterating is also needed for streaming.
* **In practice:** don't add lookups by key on JSON input. See `validate_json_by_iteration()` in `src/validators/model_fields.rs`.
* **Source:** [pydantic-core#1620](https://github.com/pydantic/pydantic-core/pull/1620).

## The core schema should say what can be reused

**Current intent**, July 2026.

* **Why:** the prebuilt mechanism makes core guess about schemas that Python built. The coupling runs the wrong way, and it has
  caused bugs.
* **In practice:** narrow fixes are fine ([#13535](https://github.com/pydantic/pydantic/pull/13535)). Avoid extending it to new cases.
* **Tried:** [#13522](https://github.com/pydantic/pydantic/pull/13522) broadened reuse.
  [#13530](https://github.com/pydantic/pydantic/pull/13530) shared identical nodes within one build. David Hewitt called it a workaround
  and would prefer a general way to map schemas to validators.
* **Related:** definition inlining should move into building the validator, so the Python cleaning pass can go
  ([#12294](https://github.com/pydantic/pydantic/pull/12294), open).
* **Sources:** [#13522](https://github.com/pydantic/pydantic/pull/13522#pullrequestreview-4806033079),
  [#13530](https://github.com/pydantic/pydantic/pull/13530#issuecomment-5115514807).

## Streaming JSON validation

**Open question**. David Hewitt has stated a preference, November 2026.

* **Preference:** move the existing validators to streaming step by step, with full error reporting.
* **Alternative:** a separate fast path for simple models. That would need an explicit decision, because its gains may not last once
  it supports unions, aliases and errors.
* **Source:** [#14123](https://github.com/pydantic/pydantic/pull/14123#pullrequestreview-5919474152).

## Don't defend against Python objects that lie

**Current intent**, 2026.

* **Why:** instances of custom Python types come from the application, not from an attacker. The
  [threat model](../../SECURITY.md#user-controlled-input) says the same.
* **Examples:** a `deque` subclass with a false `maxlen`, a metaclass whose `__eq__` matches a builtin, annotations with side effects.
* **The limit:** JSON and plain Python data are always hostile, and memory safety always matters.
* **Sources:** [#13757](https://github.com/pydantic/pydantic/pull/13757#discussion_r3923936699),
  [#13573](https://github.com/pydantic/pydantic/pull/13573#discussion_r3704181628).

## `Iterable[T]` is lazy today, and shouldn't be

**Current intent**, September 2025.

* **Today:** it validates each item as you iterate, and can be consumed once. The documentation describes this as normal.
* **Direction:** validate eagerly, and leave lazy validation to `Iterator` and `Generator`. Don't make other types lazy.
* **Source:** [#9541](https://github.com/pydantic/pydantic/issues/9541#issuecomment-3319086961).

## `serialize_as_any` or `polymorphic_serialization`

**Current intent**, November 2025.

* **The difference:** `polymorphic_serialization` serializes a subclass of a model or dataclass as its own class.
  `serialize_as_any` affects every field, including types that `Any` can't serialize.
* **In practice:** point users to the first. Don't make the second behave like it.
* **Sources:** [pydantic-core#1881](https://github.com/pydantic/pydantic-core/pull/1881),
  [#12382](https://github.com/pydantic/pydantic/issues/12382#issuecomment-3497015946).

## Serializing any object that has a `__dict__`

**Current intent**, June 2026.

* **Today:** a field typed as a model serializes any object with a `__dict__`, without a warning. A union containing that model doesn't.
* **Not a union bug:** the fallback for the single model is the odd part. Don't extend it.
* **Source:** [#13327](https://github.com/pydantic/pydantic/issues/13327#issuecomment-4830601198).

## Keys of JSON objects should survive a round trip

**Current intent** *(inferred)*, June 2025.

* **Today:** tuple keys are joined with commas, so `('v1,', 'v2')` becomes `"v1,,v2"` and can't be read back.
* **In practice:** a new type used as a key should round trip or raise an error.
* **Source:** [#11950](https://github.com/pydantic/pydantic/issues/11950#issuecomment-2958219075).

## Garbage collection

**Current intent**, October 2026.

* **Deliberate:** definition references have an empty traversal in `validators/definitions.rs`. They are how recursive schemas loop.
* **In practice:** fix leaks that real code hits. Don't chase contrived ones, because the handling needs a redesign or support from PyO3.
  `src/py_gc.rs` explains who may traverse an `Arc`.
* **Sources:** [#13819](https://github.com/pydantic/pydantic/pull/13819#discussion_r4273084532),
  [#13625](https://github.com/pydantic/pydantic/issues/13625#issuecomment-5461857191).

## `model_validate_strings()` has open questions

**Open question**, February 2026.

* How it should treat `None`, lists and mappings isn't settled. Accepting `'None'` could conflict with accepting JSON later.
* **Until then:** don't extend it by analogy with the other modes.
* **Source:** [#12377](https://github.com/pydantic/pydantic/issues/12377#issuecomment-3867884415).

## After validators report the original input

**Open question**.

* **Today:** if a before validator changes a value and an after validator rejects it, the error shows the original input.
* **Tried:** [pydantic-core#1278](https://github.com/pydantic/pydantic-core/pull/1278#issuecomment-2491539196). The split between the model and
  model-fields validators made it leak an intermediate value.
