# `pydantic-core`: validation and serialization in Rust

Read the [root guide](../AGENTS.md) first. These are things that the code doesn't tell you.

It is due to become an internal part of `pydantic` in V3. Until then, each version works with exactly one Pydantic version.

* **Validators don't know what kind of input they have.** Put input-specific behavior in the `Input` implementations.
* **Iterate JSON objects, don't look keys up,** so that parsing can become lazy and streamed. But still run user code in field order.
* **State must survive every call between validators or serializers:** exactness, number of fields set, input type, field name and flags. It must
  not leak from one union branch into the next. Test inside a union and behind a wrap function.
* **Smart unions prefer the most exact match,** so `"0"` stays a `str` in `Decimal | str`. A new validator must report how exact its match was.
  Don't tune the ranking for one case.
* **A serializer has three paths:** `to_python`, `json_key` and `serde_serialize`. Change and test them all, and `infer.rs` for `Any`. A node may be
  wrapped by a function, a default or a reference, so don't match on its concrete type.
* **Lax mode may change a value's type, but not lose part of it.** Call Python's own constructor for Python input when its rules are the ones users expect.
* **Avoid extending the prebuilt mechanism.** It guesses about schemas that Python built. The schema should say what can be reused.
* **A new execution path should lead somewhere general.** Before adding a fast path for some schemas, agree whether it stays that way.
* **An error's `type` is a promise.** Never change it for an existing failure in V2. For a new failure, reuse a type that fits, or add one to
  `errors/types.rs`.
* **Keep `CombinedValidator` small.** Every node pays for the largest variant, so box large and rare ones.
* **Avoid new `unsafe`.** Explain why it holds in a `SAFETY:` comment. Memory safety bugs are always security issues.
* **Input can be huge, deeply nested or cyclic.** Use the recursion guard, and truncate values in messages.
* **The empty garbage collection traversal on definition references is deliberate.** Recursive schemas loop through them.
* **Validation is synchronous and holds the GIL on purpose.** It keeps calling into Python.

**A new core schema type** touches many files. Follow [#13824](https://github.com/pydantic/pydantic/pull/13824). If it replaces Python code, land
tests of the current behavior first. Easy to miss: `schema_gather.rs`, support under `Any` (`ob_type.rs` and `infer.rs`), constraints in
`_known_annotated_metadata.py`, JSON Schema, and the docs.

## Building

`uv run` rebuilds when Rust sources change, without optimizations. Never measure performance with that build. Use
`make -C pydantic-core build-prod`, then `uv run --no-sync`. `make lint-rust` runs Clippy with warnings as errors.
