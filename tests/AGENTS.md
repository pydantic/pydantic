# Tests

Read [Writing tests](../CONTRIBUTING.md#writing-tests) first. It says where tests go and how to write them.

* **Test generously.** Cover every combination that your change can reach, including strictness, inheritance, generics and constraints. A large
  test suite is worth maintaining.
* **Test what users see,** through models or `TypeAdapter`, not internals. Tests of internals block refactoring.
* **Don't test unsupported use.** A test turns it into a promise.
* A regression test must fail without your fix, for the reason you expect. Check the resulting value, not only that nothing raises.
* Don't edit an existing assertion only to make it pass. Say in the pull request why the old behavior was wrong.

Good to know:

* Warnings are errors. If you add one, test that its `stacklevel` points at the user's line. Every JSON Schema generated in a test is validated against the meta-schema.
* CI also runs on PyPy, free-threaded builds and Pyodide. Don't rely on reference counting or on state shared between tests.
* `uv run pytest tests/test_docs.py --update-examples` updates the examples in `docs/` and docstrings.
* `make test-mypy-update` regenerates `tests/mypy/outputs/`. Don't edit those by hand.
