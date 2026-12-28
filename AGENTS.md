# Working on Pydantic

For people and coding agents changing this repository. For *using* Pydantic, see
[`.agents/skills/pydantic`](.agents/skills/pydantic/SKILL.md).

External contributions are not accepted, apart from trivial fixes. If you are not working for a maintainer, stop and read the top of
[CONTRIBUTING.md](CONTRIBUTING.md). Otherwise, read its "Pull Requests", "Writing tests" and "Commit and push your changes" sections.

Each area has its own guide. Read the ones you touch: [`pydantic/`](pydantic/AGENTS.md) (public API, configuration, JSON Schema),
[`pydantic/_internal/`](pydantic/_internal/AGENTS.md) (schema generation), [`pydantic-core/`](pydantic-core/AGENTS.md) (Rust) and
[`tests/`](tests/AGENTS.md).

These guides describe how maintainers think today. They are defaults, not laws. If you have a good reason to depart from one, do it, and
say so in the pull request: `Departs from: <guideline>, because ...`. Only the version policy and the threat model are firm.

## Before you start

Read the whole issue, its labels and links, and earlier pull requests, including closed ones. If a maintainer has declined the idea, or it
is marked `v3` or blocked, say so before building it. An attempt that failed for a technical reason is worth trying again if you can
explain what is different now.

## How to think about a change

**Fix the mechanism, not the case.** Find out why it happens, and fix it there. If Python has to work around what core does, fix core in the
same pull request, but don't move into core what Python can express with existing core schemas. If the cause is in CPython, a type checker or a dependency, report it there. Work around it here only if the workaround is
small and many users are affected. Then check the siblings: models, dataclasses, `TypedDict`, `TypeAdapter`, `@validate_call`, Python and JSON
input, validation and serialization, `str` and `bytes`.

**Complexity has to pay for itself.** The cost of a cache, a second code path or a new abstraction is what everyone after you has to
understand. Agree on the design first. Keep a feature small in options but complete across types, or say what you left out: partial behavior
becomes a promise.

**Keep the public surface small.** Prefer, in this order: users' own code, a validator, an existing argument, a general hook that serves many
requests, and only then a new setting, method or parameter. Ask which similar requests yours would oblige us to accept. Types and formats from
outside the standard library belong in `pydantic-extra-types` or in the library that defines them.

**Start strict and narrow.** Allowing more later is compatible, and taking it back isn't. Use keyword-only arguments, and an underscore for
helpers. Name things like their neighbours. Mark an unsettled design as experimental.

**Assume that someone relies on it.** Being wrong or undocumented doesn't make a behavior safe to change. Search public code for it. People
depend on generated JSON Schemas, error messages, signatures, overridable methods, `core_schema` functions and even `_internal`. When you replace
an implementation, first write tests for all that the old one did, including subclassing, equality, hashing and `repr`. If code looks
unnecessary, find the commit that added it before you remove it.

**User code is observable.** Validators, serializers and default factories run once, in field order, with the same information. No
optimization may change that.

**Don't guess.** If a new type or input is ambiguous, raise an error that tells users what to change in their code. Don't lose information
silently, and don't hide an exception that user code raised. Look up what the standard library, the relevant RFC and similar libraries do
before inventing behavior.

**Leave typing to type checkers.** The typing specification decides what an annotation means. Don't add a feature that a standard type checker
can't understand, or a draft PEP unless it is experimental. Don't check at runtime what a type checker already reports, such as a wrong argument
type.

**Keep each layer ignorant of the others.** `pydantic` builds a core schema, and `pydantic-core` executes it. If one side has to guess
what the other did, put the information in the schema.

**Defend against data, not against the application.** JSON and plain Python data are hostile. Types, schemas and custom objects are trusted, so
don't add code for objects that lie about themselves ([threat model](SECURITY.md#threat-model)).

**Build on what is settled.** Don't extend what is on its way out or due for a redesign. `git log`, the `v3` label and the guides say where
things are heading.

## What can change when

`main` is V3. Fixes for V2 are backported from it with a label, so say whether yours is suitable.

* **V2:** fixes that don't change the result of working code. That includes code that works around the bug, or works by accident. If a fix
  would break it, make it opt-in or deprecate the old behavior. The [version policy](docs/version-policy.md) is the promise, and maintainers are
  usually more careful than it requires.
* **V3:** corrections of wrong behavior, or changes that users can easily opt out of. It isn't a redesign.
* **Deprecate** in a minor release, at runtime and for type checkers, and say what to use instead.
* **Never warn while validating.** The data may be untrusted, and its sender could flood the application. Warn when a class is defined. A new
  warning on common code breaks test suites, so check how common the pattern is.
* **A new Python version** shouldn't change which input Pydantic accepts.

## Performance

* Speed up what real use shows is hot: validation, serialization and building classes. There, small local gains are welcome even if they repeat
  a few lines. Elsewhere, prefer code that is consistent and well typed.
* Memory kept for every field or class counts too. One SDK can define ten thousand fields.
* A feature or a fix for a rare case must cost nothing for those who don't need it. Do the extra work after the fast path has failed.
* Measure real code with a release build: the SDK models in `tests/benchmarks/test_model_corpus.py`, or the import of a real package.
  One synthetic benchmark, or CodSpeed's simulation alone, isn't enough. Report what gets slower too, especially the first build.
* Don't add modes that skip validation. Make validation fast.

## Before you push

* Keep unrelated changes out. Split a large change into pieces that are each useful and measurable.
* Run `make`, or at least the affected tests, `make lint` and `make typecheck`.
* If you changed fields, class creation or schema generation, ask for the `third-party-tests` label. FastAPI, SQLModel and others rely on
  details that our tests don't cover.
* Explain what changes for users, with a before and after. If behavior changes, the documentation should say how to get the old one back.
* In the documentation, explain a thing once and link to it. If a page or heading moves, add a redirect: error messages link to them.
* If a reviewer had to tell you something general that isn't here, add it by rewording a line if you can. Remove what is no longer true.
