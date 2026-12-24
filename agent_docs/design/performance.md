# Performance

## What makes an optimization easy to accept

**Current intent** *(inferred from outcomes)*, July to December 2026.

* **Local speedups** with no change in behavior are welcome, even with a little repetition.
* **A cache, a second code path or a set of special cases** needs its design agreed first. The cost is what the next person has to
  understand.

| Accepted | Why it was easy |
| --- | --- |
| [#13523](https://github.com/pydantic/pydantic/pull/13523) | Removed an exponential walk |
| [#13528](https://github.com/pydantic/pydantic/pull/13528) | Boxed four large, rare validators. A test keeps the size down |
| [#13573](https://github.com/pydantic/pydantic/pull/13573) | Replaced comparisons with a table lookup |
| [#13726](https://github.com/pydantic/pydantic/pull/13726) | Repeats a few lines to avoid work for every field |
| [#14113](https://github.com/pydantic/pydantic/pull/14113), [#14340](https://github.com/pydantic/pydantic/pull/14340) | Avoided small allocations |

| Not accepted | What was missing |
| --- | --- |
| [#13530](https://github.com/pydantic/pydantic/pull/13530) | Solved one schema build. A general design was preferred |
| [#13542](https://github.com/pydantic/pydantic/pull/13542) | Regressed on other benchmarks |
| [#14222](https://github.com/pydantic/pydantic/pull/14222) | Wrote to classes that Pydantic doesn't own |

A large branch is easier to take in pieces. [#14171](https://github.com/pydantic/pydantic/pull/14171),
[#14172](https://github.com/pydantic/pydantic/pull/14172) and [#14173](https://github.com/pydantic/pydantic/pull/14173) split one into
small changes, each measured alone.

## How to measure

**Current intent**, August and November 2026.

* **Use a release build:** `make -C pydantic-core build-prod`, then `uv run --no-sync`. The default build is unoptimized.
* **Don't rely on CodSpeed alone.** It simulates the processor. It missed a slowdown that showed up locally
  ([#14205](https://github.com/pydantic/pydantic/pull/14205)), and a local run is what showed that a change made no difference to importing a real package
  ([#13615](https://github.com/pydantic/pydantic/pull/13615#issuecomment-5237139748)).
* **Use real code:** `tests/benchmarks/test_model_corpus.py` builds the models of the MCP, OpenAI, Anthropic and Google Gen AI SDKs.
  Time an import with `hyperfine` and `PYDANTIC_DISABLE_PLUGINS=1`, because installed plugins add their own import time.
* **Report the cold path too.** A cache can make the first build slower, and most applications build each model once.

## The GIL is held during validation

**Current intent**, March 2026.

* **Why:** validation runs many Python operations, so it would be released and taken again constantly.
* **Source:** [#12863](https://github.com/pydantic/pydantic/issues/12863#issuecomment-4023503229).

## Don't abort on panic

**History**, 2024.

* **Why:** a panic would end the user's process and not raise an exception. There was no clear gain either.
* **Source:** [pydantic-core#1159](https://github.com/pydantic/pydantic-core/pull/1159#issuecomment-2018092892).
