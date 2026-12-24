# Schema generation

Covers `pydantic/_internal/_generate_schema.py` and the modules around it.

## Users shouldn't need to write core schemas

**Current intent**, 2024 to 2026.

* **Why:** `__get_pydantic_core_schema__()` ties users to the shape of core schemas, which limits how they can change.
* **In practice:** avoid new features that make users build or edit a core schema. Don't expose `GenerateSchema` or build on it from
  outside, because it may not exist in V3.
* **Watch out:** core schema contents may change under the version policy, but people call the functions in `core_schema.py` directly.
  [#11085](https://github.com/pydantic/pydantic/pull/11085) changed validator function schemas and
  [broke Beanie](https://github.com/BeanieODM/beanie/pull/1095). Treat their signatures as public.
* **Revisit if:** the type handler API in [#14194](https://github.com/pydantic/pydantic/pull/14194) lands or is dropped.
* **Sources:** [#14272](https://github.com/pydantic/pydantic/issues/14272#issuecomment-6818416507),
  [#10036](https://github.com/pydantic/pydantic/issues/10036).

## Give a standard library container its own core schema

**Current intent**, September 2026.

* **Why:** a type built from validator wrappers hides its inner schema. Constraints then fall back to Python validators and give
  wrong JSON Schema keywords. Changing how constraints reach a wrapped schema is a breaking change.
* **Examples:** `deque` ([#13757](https://github.com/pydantic/pydantic/pull/13757)), `OrderedDict`
  ([#13796](https://github.com/pydantic/pydantic/pull/13796)), `Counter`
  ([#13824](https://github.com/pydantic/pydantic/pull/13824)). `defaultdict` still uses wrappers.
* **Revisit if:** [#11576](https://github.com/pydantic/pydantic/issues/11576#issuecomment-3572480607) is settled. It covers applying
  constraints to wrapped schemas.
* **How:** [recipes.md](../recipes.md#add-a-core-schema-type).

## Forward references resolve only where the type was defined

**Current intent**, October 2026.

* **Why:** a rebuild can be triggered far from the definition. Looking in the caller's namespace could bind an unrelated type with
  the same name. A clear error is better than a lookup that works by accident.
* **Known gap:** two `xfail` tests in `tests/test_forward_ref.py` cover inherited references resolved in the wrong module.
* **Sources:** [#13922](https://github.com/pydantic/pydantic/pull/13922),
  [#13994](https://github.com/pydantic/pydantic/pull/13994).

## Rebuilding on first use is regretted, but stays

**Current intent** for V2, May 2025.

* **Why:** it is why the mocks exist, and why two threads can race to build a class. Users depend on it.
* **In practice:** `model_rebuild()` holds the lock. Don't add a path that builds or replaces a validator outside it.
* **Tried:** locking every path that creates a model ([#11851](https://github.com/pydantic/pydantic/pull/11851)). It was closed, partly
  because the next new path would be easy to forget. Checking completeness in core
  ([#11890](https://github.com/pydantic/pydantic/pull/11890)) and locking inside the rebuild
  ([#13438](https://github.com/pydantic/pydantic/pull/13438)) replaced it.
* **Open:** whether V3 should need an explicit `model_rebuild()`.
* **Source:** [#11851](https://github.com/pydantic/pydantic/pull/11851#issuecomment-2862616064).

## Caching generated schemas

**History**, 2024 to 2026. A real gap, with several attempts behind it.

* **The gap:** a model's schema is reused by other models. A `TypedDict` or dataclass schema is not reused across builds, which is slow
  for large graphs ([#14231](https://github.com/pydantic/pydantic/issues/14231)).
* **What makes it hard:**
    * Schemas are edited in place by hooks, annotations and cleaning, so a cached one must be copied.
    * The result depends on configuration, namespaces and type variables, so the type alone is not a safe key.
    * A cached schema needs the definitions it refers to, including ones that were only read.
    * Working out the key can cost as much as building the schema.
* **Tried:**

| Attempt | Result |
| --- | --- |
| [#10302](https://github.com/pydantic/pydantic/pull/10302): global cache by type | Closed. Tracking definitions added too much complexity |
| [#13542](https://github.com/pydantic/pydantic/pull/13542): cache "pure" annotations | Closed after benchmark regressions |
| [#14217](https://github.com/pydantic/pydantic/pull/14217): cache nested `TypedDict` graphs | Closed as too complicated |
| [#14222](https://github.com/pydantic/pydantic/pull/14222), [#14229](https://github.com/pydantic/pydantic/pull/14229): store the schema on the `TypedDict` | Closed. Simpler and faster on repeat builds, but it writes to a class Pydantic doesn't own |
| [#14210](https://github.com/pydantic/pydantic/pull/14210): cache lists of builtin types only | Open. Helps one benchmark, no clear change on real SDKs |

* **A new attempt should** show a gain on the model corpus, and cover the configuration bug below.

## Nested types can take the wrong parent's configuration

**Open question**, known bug [#14230](https://github.com/pydantic/pydantic/issues/14230).

* **What happens:** two `TypedDict`s with different configuration share a nested one. Its schema is built once, so the first parent
  wins. Swapping the order of two fields changes the result.
* **Why it isn't a quick fix:** the reference that identifies a definition doesn't include configuration
  ([explained in 2023](https://github.com/pydantic/pydantic/pull/8335#discussion_r1420651962)).
* **To decide:** put configuration in the reference, resolve it at runtime in core, or stop inheriting it.

## Generic models: caching incomplete types early

**History**, July 2026.

* **Tried:** [#13538](https://github.com/pydantic/pydantic/pull/13538) put incomplete types in the generic cache to fix recursion.
* **What went wrong:** it broke unhashable parameters, could recurse forever through `__init_subclass__`, and risked a deadlock.
* **Direction:** in V3, make a parametrized model a `GenericAlias` and not a subclass.
* **Revisit if:** you have a design that handles all three.
* **Source:** [closing comment](https://github.com/pydantic/pydantic/pull/13538#issuecomment-5120021338).

## Schemas are walked after generation

**History**, November 2024.

* **Why:** user hooks copy and replace schemas, so a node's identity while it is being built means nothing. Collecting information
  from the finished schema is safer.
* **Source:** [#10655](https://github.com/pydantic/pydantic/pull/10655#issuecomment-2477151078).
