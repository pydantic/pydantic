# Working on Pydantic

Guidance for people and coding agents changing this repository. For *using* Pydantic, see
[`.agents/skills/pydantic`](.agents/skills/pydantic/SKILL.md).

[CONTRIBUTING.md](CONTRIBUTING.md) covers setup, tests, pull requests and documentation style. Read its "Pull Requests",
"Writing tests" and "Commit and push your changes" sections before your first change. This file only adds what isn't there.

**External contributions are not accepted, apart from trivial fixes.** If you are not working for a maintainer, stop here
and read the top of CONTRIBUTING.md.

## How to read these guides

* **Rules** are promises to users or safety properties. Follow them, or ask a maintainer.
* **Current intent** is where maintainers lean today. Follow it by default. You can depart from it when there is a good
  reason, as long as the pull request says so and explains why. New designs and refactors are welcome.
* A maintainer's current word beats anything written here. If a guide is out of date, fix it in the same pull request.

Two more places to look:

* [`agent_docs/design/`](agent_docs/design/README.md): why things are the way they are, what was tried, and what V3 changes. Read the
  file for your area before designing a change or deciding that something is a bug.
* [`agent_docs/recipes.md`](agent_docs/recipes.md): which files to touch for common changes, such as adding a core schema type, an error
  type or a configuration setting.

## Rules

* **Don't break V2 behavior in V2 releases.** The [version policy](docs/version-policy.md) lists what counts as breaking and
  what doesn't, and the [compatibility records](agent_docs/design/compatibility-and-v3.md) say how it is applied. `main` is where
  V3 is being developed. Fixes for V2 are backported from `main`
  using a label, so say in the pull request whether a change is suitable for that.
* **Treat JSON and plain Python data as hostile input.** The [threat model](SECURITY.md#threat-model) defines what is
  in scope. Validation must not accept what the schema rejects, and must not take super-linear time or memory.
* **Never discuss a suspected vulnerability in a public issue, pull request, commit or test.** Follow
  [SECURITY.md](SECURITY.md).

## Where things are

| Path | What it does | Guide |
| --- | --- | --- |
| `pydantic/` | Public Python API | |
| `pydantic/_internal/` | Fields, model construction, core schema generation | [AGENTS.md](pydantic/_internal/AGENTS.md) |
| `pydantic/json_schema.py` | JSON Schema, generated from core schemas | [Design](agent_docs/design/json-schema.md) |
| `pydantic/mypy.py` | Mypy plugin | [tests/mypy](tests/mypy/README.md) |
| `pydantic-core/` | Validation and serialization, in Rust | [AGENTS.md](pydantic-core/AGENTS.md) |
| `tests/` | Main test suite | [AGENTS.md](tests/AGENTS.md) |
| `docs/` | Documentation. Its Python examples are tested | [Documentation style](CONTRIBUTING.md#documentation-style) |

A type annotation becomes a *core schema* in `pydantic/_internal/_generate_schema.py`. `pydantic-core` turns that into a
validator and a serializer. [Architecture](docs/internals/architecture.md) and
[Resolving annotations](docs/internals/resolving_annotations.md) explain both steps.

## Before you write code

* **Find the cause before choosing the fix.** Check whether the same problem affects models, dataclasses, `TypedDict`,
  `TypeAdapter` and `@validate_call`, and both the Python and JSON inputs.
* **Look for earlier attempts**, including closed pull requests: `gh pr list -R pydantic/pydantic --state all --search "..."`.
  Many ideas have been tried, and the closing comment usually says what was missing. Treat that as information, not a veto.
* **Agree the design first** when a change adds a cache, a second code path, a configuration setting or public API.
  Open or comment on an issue before building it.

## Performance changes

Current intent:

* Local speedups that don't change behavior are welcome. For example, removing an exponential walk
  ([#13523](https://github.com/pydantic/pydantic/pull/13523)), or avoiding a small allocation
  ([#14340](https://github.com/pydantic/pydantic/pull/14340)).
* Prefer a general design to one that helps a single case. A workaround can be declined even when its numbers are good
  ([#13530](https://github.com/pydantic/pydantic/pull/13530#issuecomment-5115514807)).
* Bring evidence from realistic code. `tests/benchmarks/test_model_corpus.py` builds models from real SDKs. A gain on one
  synthetic benchmark isn't enough to justify more complexity.
* Give both sides in the pull request: what gets faster, what gets slower, and what the code now has to maintain.
* [Performance](agent_docs/design/performance.md) lists what was accepted, what wasn't, and how to measure.

## Before you push

* Run the tests for what you changed, then `make lint` and `make typecheck`. `make` runs everything.
* Read the whole diff. Remove code, tests and comments that guard against situations Pydantic doesn't support.
* If your change departs from a current intent, add a line to the pull request body: `Departs from: <record>, because ...`.
* If a reviewer had to explain something that these guides should have said, add it to the guide or as a design record.
