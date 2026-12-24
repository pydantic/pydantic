Apply these to every finding.

## Flag what this pull request introduces

Raise a finding only for a problem that the added or changed lines create. If a bug was already there in code that the pull
request moves, re-indents or sits next to, leave it out.

## Verify before flagging

Confirm the mechanism first: read the function being called, and check that the input you describe can reach it through the
public API. If you can't confirm it, don't raise it.

## Use the repository's own boundaries

* `docs/version-policy.md` says what counts as a breaking change. Changes it allows in minor releases are not regressions.
* `SECURITY.md` defines the threat model. Don't ask for protection against cases it puts out of scope, such as crafted
  Python types.
* Don't ask for handling of unsupported use, such as schema hooks patched directly onto standard library classes.
* `agent_docs/design/` records behavior that looks wrong but is deliberate. Check there before calling something a bug. Don't cite a
  "History" record as a reason against a change.
* "Current intent" in an `AGENTS.md` file or a design record is a default, not a requirement. A pull request may depart from it if its
  description says so and explains why.
