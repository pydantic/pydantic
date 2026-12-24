# Design records

Why Pydantic is the way it is, what has been tried, and where it is heading. Read the file for the area you are changing
before you design a change, and before you conclude that something is a bug.

**Status: draft.** These records were collected from pull requests, issues and the code on 2026-12-24. The maintainers have
not confirmed them yet. Records marked *(inferred)* are a pattern that nobody stated outright.

| File | Covers |
| --- | --- |
| [compatibility-and-v3.md](compatibility-and-v3.md) | What can change when, and what V3 changes |
| [schema-generation.md](schema-generation.md) | Core schemas, annotations, forward references, generics, caching |
| [fields-and-config.md](fields-and-config.md) | `FieldInfo`, configuration, inheritance, the `BaseModel` namespace |
| [validation-and-serialization.md](validation-and-serialization.md) | `pydantic-core`, unions of input types, `Any`, garbage collection |
| [json-schema.md](json-schema.md) | JSON Schema output and its generator |
| [performance.md](performance.md) | What gets accepted, how to measure, what was tried |

## How to use a record

Each record has one of these labels:

* **Rule**: a promise to users or a safety property. Follow it, or ask a maintainer.
* **Current intent**: the default today. You can depart from it. Say so in the pull request: `Departs from: <record>, because ...`.
* **History**: something that was tried. Read it before trying again. It is never a reason to reject a new attempt that deals
  with what went wrong.
* **Open question**: not decided. Don't settle it silently inside another change. Ask.

A record describes intent at a point in time, so check its date and its "Revisit if" line. When the code and a record disagree,
find out which one is out of date. A maintainer's current word beats a record.

## Changing a record

Update the record in the same pull request that changes the intent. Replace what it says, and keep a line of history only if
someone is likely to try the old approach again. Delete records that no longer help. Add one when a reviewer had to explain
something that the code and documentation don't show. A record needs a public source. It must not describe unfixed
vulnerabilities.
