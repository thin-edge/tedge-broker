# Changes of nats-server

nats-server defines how the broker behaves towards NATS clients. For each of its releases,
this says which changes apply here. The skill `upstream-sync` describes how it is done, and the
decisions mean:

- **applies**: changed here too
- **covered**: was right here already, with a test that shows it
- **not affected**: cannot happen here, for the reason given
- **open**: applies, with an issue for it
- **out of scope**: about something the broker does not have

The tests run against the version in `tests/nats-server-version`.

The entries of the release notes are numbered from the top, without the points below an entry:
`just upstream-check <version> --list` shows the numbers, and `just upstream-check <version>`
whether each has a decision. A section looks like this:

```markdown
## 2.15.4

The [release notes](...) have 89 entries: 9 applies, 11 covered, 21 not affected, 1 open, 47 out of scope.

| No. | Change | Decision | Here |
|---|---|---|---|
| 25 | Extra space in `MSG` ([#8967](...)) | covered | `TestJSParity_AnswersHaveNoExtraSpace` |

Out of scope, by what they are about:

- monitoring: 79 (#8968), 80 (#8985)
```

## 2.15.3 and earlier

The broker was written against the behavior of 2.15.3, which the conformance suite checks. Its
release notes, and those before it, have not been gone through entry by entry.
