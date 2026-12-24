# `pydantic-core`

The Rust implementation of validation and serialization. Read the [root guide](../AGENTS.md) first.

It is a workspace member of the `pydantic` repository, and is expected to become an internal part of `pydantic` in V3
([version policy](../docs/version-policy.md#pydantic-v3-and-beyond)).

## Where to look

| Path | What it does |
| --- | --- |
| `python/pydantic_core/core_schema.py` | The core schema types: the contract with `pydantic` |
| `src/validators/` | One validator per core schema type, combined in the `CombinedValidator` enum |
| `src/input/` | The `Input` trait, with implementations for Python, JSON and string input |
| `src/serializers/` | Serialization. `type_serializers/` has one file per type |
| `src/errors/types.rs` | Error types and messages |
| `src/common/prebuilt.rs` | Reusing validators and serializers already built for another class |

## Building and testing

`uv run` rebuilds the extension when Rust sources change, using the `dev` profile. **Never measure performance with that
build.** Use `make -C pydantic-core build-prod`, then `uv run --no-sync`.

* From the repository root: `uv run pytest tests/pydantic_core` runs these tests, and `make lint-rust` runs `rustfmt` and
  Clippy with warnings as errors.
* Prefer adding tests to the main `tests/` directory, through `BaseModel` or `TypeAdapter`. Tests in this directory must not
  import `pydantic`.

## Rules

* **Memory safety bugs are security issues**, whichever component they are in ([threat model](../SECURITY.md#scope)). Avoid
  new `unsafe`. Where it is needed, keep it small and add a `SAFETY:` comment saying why it holds.
* **Don't change an error's `type`.** Users match on it. Messages and context may change in minor releases.
* **Handle recursion deliberately.** Input can be deeply nested, and Python input can be cyclic. See `src/recursion_guard.rs`.

## Current intent

[Validation and serialization](../agent_docs/design/validation-and-serialization.md) has the reasons and history, and several behaviors
that look like bugs but aren't. [recipes.md](../agent_docs/recipes.md) lists every file that a new core schema type touches.

* **Validators shouldn't know which kind of input they have.** Put input-specific behavior behind the `Input` trait
  ([review](https://github.com/pydantic/pydantic/pull/14339#discussion_r4678089220)).
* **Avoid making the prebuilt mechanism guess more about Python-built schemas.** That coupling has caused several bugs. A
  design where the core schema says what can be reused is preferred
  ([review](https://github.com/pydantic/pydantic/pull/13522#pullrequestreview-4806033079)).
* **New execution paths should lead somewhere general.** Before adding a fast path for a subset of schemas, agree whether it
  is meant to stay a subset ([review](https://github.com/pydantic/pydantic/pull/14123#pullrequestreview-5919474152)).
* **Keep `CombinedValidator` small.** Every node in a validator tree pays for its largest variant, so large and rarely used
  validators are boxed.
