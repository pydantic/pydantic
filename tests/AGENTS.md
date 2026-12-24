# Tests

Where tests go and how to write them is in [CONTRIBUTING.md](../CONTRIBUTING.md#writing-tests). This file covers what else
to expect. Read the [root guide](../AGENTS.md) first.

## Running them

* `uv run pytest tests/test_main.py -k name` runs a few tests. `make test` runs everything except the type checker suites.
* `tests/pydantic_core` is a symlink to `pydantic-core/tests`.
* `uv run pytest tests/test_docs.py --update-examples` checks and updates the examples in `docs/` and in docstrings.
* Benchmarks run as ordinary tests by default. `make benchmark` times them.

## What to expect

* **Warnings are errors.** Use `pytest.warns()` when a test triggers one on purpose.
* **Every JSON Schema generated in a test is validated** against the 2020-12 meta-schema. For a deliberately invalid one, use
  the `skip_json_schema_validation` marker.
* **CI also runs on PyPy, GraalPy, free-threaded builds and Pyodide.** Don't rely on reference counting, or on state shared
  between tests.

## Type checking tests

There are two separate suites:

* [`tests/typechecking/`](typechecking/README.md) checks Pydantic's own type hints with several type checkers.
* [`tests/mypy/`](mypy/README.md) checks the Mypy plugin. Don't edit `outputs/` by hand. Run `make test-mypy-update` and
  review what changed.

## Writing a good regression test

* Check that it fails without your fix, for the reason you expect.
* Test the behavior users see, not the internals that produce it.
* Don't edit an existing assertion just to make it pass. If the old behavior was wrong, say so in the pull request.
