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

The entries of the release notes are numbered from the top, counted from the Go version, without
the points below an entry, as some pull requests have several entries and some entries name none:
`just upstream-check <version> --list` shows the numbers, and `just upstream-check <version>`
whether each has a decision.

## 2.15.4

The [release notes](https://github.com/nats-io/nats-server/releases/tag/v2.15.4) have 89 entries: 9 applies, 11 covered, 21 not affected, 1 open, 47 out of scope.

| No. | Change | Decision | Here |
|---|---|---|---|
| 7 | Post-quantum keys ([#9004](https://github.com/nats-io/nats-server/pull/9004)) | applies | Not the keys (ML-DSA is not supported), but what came with them and the notes do not mention: a `CONNECT` may be longer than `max_control_line`, for long user JWTs. Here in operator mode only, up to 64 KiB, less with little RAM; `TestJWT_LongUserJWT`. And three more: nobody can log in any more once the JWT of the operator has expired, `TestJWT_OperatorExpires`; the own key of a strict operator signs no accounts, even if it is listed as a signing key; and `allowed_algorithms`, a restriction that the broker does not support and now refuses |
| 9 | Connection counts without an exclusive lock ([#8905](https://github.com/nats-io/nats-server/pull/8905)) | not affected | There is no such lock |
| 12 | Heartbeats of the consumers behind mirrors and sources ([#8723](https://github.com/nats-io/nats-server/pull/8723)) | not affected | Mirrors and sources read the store of their origin, without a consumer |
| 13 | Less contention on the account usage ([#8893](https://github.com/nats-io/nats-server/pull/8893)) | not affected | One thread owns all streams |
| 14 | Fewer allocations in direct gets ([#8879](https://github.com/nats-io/nats-server/pull/8879)) | not affected | Speed only, of their code |
| 15 | Acks do not scan large gaps ([#8938](https://github.com/nats-io/nats-server/pull/8938)) | not affected | What is pending is kept in a map, and the ack floor comes from its first entry |
| 16 | Consumer lookups do not wait for the store ([#8939](https://github.com/nats-io/nats-server/pull/8939)) | not affected | One thread, no locks |
| 17 | Counts per subject are updated in bulk ([#8950](https://github.com/nats-io/nats-server/pull/8950)) | not affected | Speed only, of their file store |
| 20 | Interest counts with overlapping wildcards ([#8896](https://github.com/nats-io/nats-server/pull/8896)) | not affected | Raft used the count. Here matches are collected, not counted |
| 21 | Response timers keep a stopped server in memory ([#8729](https://github.com/nats-io/nats-server/pull/8729)) | not affected | There are no timers: responses have a deadline that is checked now and then |
| 22 | A subscription that closes takes the message of others with it ([#8915](https://github.com/nats-io/nats-server/pull/8915)) | not affected | Every subscription is delivered to on its own |
| 23 | First replies of service imports are lost ([#8929](https://github.com/nats-io/nats-server/pull/8929)) | not affected | The reply subject is known before the request is routed |
| 25 | Extra space in `MSG` ([#8967](https://github.com/nats-io/nats-server/pull/8967)) | covered | `TestJSParity_AnswersHaveNoExtraSpace` |
| 26 | Accounts of all operators are trusted ([#8989](https://github.com/nats-io/nats-server/pull/8989)) | covered | `TestJWT_SeveralOperators`. Updates and deletions through the resolver are not supported |
| 27 | Operators that disagree about the system account are refused ([#8989](https://github.com/nats-io/nats-server/pull/8989)) | applies | The last one won, and a different `system_account` in the configuration was used, also one that is not the key of an account; `TestJWT_SeveralOperators` |
| 28 | `>` is not permitted by a rule with `*` (no pull request named) | applies | Right for clients (`TestAuth_WildcardsInSubscribeRules`). As a leaf, the broker did not announce a subscription that a deny rule of the hub covers in part only, so its messages were missing; `TestLeaf_HubDenyRulesLeaveWiderSubscriptions` |
| 37 | Reserved storage in the account info ([#8886](https://github.com/nats-io/nats-server/pull/8886)) | applies | It was always 0. Copies do not count, as a stream has one; `TestJSParity_ReservedStorage` |
| 38 | Metadata and its checksum are written in two steps ([#8887](https://github.com/nats-io/nats-server/pull/8887)) | not affected | One file, replaced atomically |
| 39 | New directories are synced ([#8887](https://github.com/nats-io/nats-server/pull/8887)) | applies | Not those above the state directory, nor its own entry; `every_directory_that_gets_a_new_one_is_synced` |
| 40 | Interest outside the filter, and messages left in work queues ([#8890](https://github.com/nats-io/nats-server/pull/8890)) | applies | The interest was right (`TestJSParity_InterestOutsideTheFilterOfAConsumer`). A message that the disk did not let the broker remove stayed for good; `consumed_messages_are_removed_once_the_disk_allows_it_again` and the tests after it. Messages that an earlier version left behind are not cleaned up: issue to be opened |
| 43 | Races between consumer stores and stream updates ([#8901](https://github.com/nats-io/nats-server/pull/8901)) | not affected | One thread |
| 47 | A deleted message acknowledges earlier ones with `AckAll` ([#8659](https://github.com/nats-io/nats-server/pull/8659)) | covered | `TestJSParity_RemovedMessagesAcknowledgeNoOthers` |
| 48 | The last delivery stays pending until the next pull ([#8918](https://github.com/nats-io/nats-server/pull/8918)) | applies | The same here; `TestJSParity_LastDeliveryIsNotAcknowledged`. And an interest stream removed such a message once the consumer had asked for messages again, though nobody took it; `TestJSParity_InterestKeepsWhatNobodyAcknowledged`. The advisory is not supported |
| 49 | First and last sequence after truncation and with filters ([#8919](https://github.com/nats-io/nats-server/pull/8919)) | not affected | Of their two stores, which disagreed; there is one here, and it has no truncation |
| 51 | Empty blocks and the state per subject after compaction ([#8920](https://github.com/nats-io/nats-server/pull/8920)) | covered | `compaction_never_changes_what_is_stored` |
| 52 | Consumer state changed while it is written is lost ([#8920](https://github.com/nats-io/nats-server/pull/8920)) | not affected | Changes after the state was taken for writing count as unsaved again |
| 53 | Removed messages come back after compaction and recovery ([#8922](https://github.com/nats-io/nats-server/pull/8922)) | covered | `deleted_messages_stay_deleted_after_reopening`, `what_the_limits_removed_does_not_come_back_once_others_are_deleted` |
| 54 | Invalid filters of sources are refused ([#8923](https://github.com/nats-io/nats-server/pull/8923)) | applies | They were accepted, for mirrors too; `TestJSParity_SourceFiltersAreChecked`. A stream that has one goes on, and can be created again with the same configuration |
| 57 | Status before the last message of a pull ([#8925](https://github.com/nats-io/nats-server/pull/8925)) | not affected | Replicated deliveries only. Here both are sent in order by one thread |
| 58 | Statuses are lost if pulls share a reply subject ([#8935](https://github.com/nats-io/nats-server/pull/8935)) | not affected | As above: no status is put off |
| 61 | Overlapping filters in work queues ([#8964](https://github.com/nats-io/nats-server/pull/8964)) | covered | `TestJSParity_WorkQueueFiltersAreCheckedOnUpdate` |
| 67 | Damaged counts in the stored consumer state ([#8942](https://github.com/nats-io/nats-server/pull/8942)) | applies | A count at its maximum ended the broker, again after every start. It stays at the maximum now, and the consumer is kept, where nats-server refuses its state; `a_damaged_delivery_count_does_not_stop_the_broker` |
| 69 | A stream that is created again finds data of the deleted one ([#8942](https://github.com/nats-io/nats-server/pull/8942)) | covered | `a_stream_whose_deletion_was_cut_short_does_not_come_back` |
| 72 | `DeliverLastPerSubject` stalls when messages are deleted ([#8956](https://github.com/nats-io/nats-server/pull/8956)) | covered | `TestJSParity_LastPerSubjectGoesOnAfterDeletedMessages` |
| 76 | A purge drops redeliveries of other subjects ([#8990](https://github.com/nats-io/nats-server/pull/8990)) | covered | `TestJSParity_PurgeKeepsRedeliveriesOfOtherSubjects` |
| 77 | 429 from streams without acks ([#9007](https://github.com/nats-io/nats-server/pull/9007)) | covered | `TestJSParity_NoAckStream` |
| 78 | Consumers delay the shutdown ([#9019](https://github.com/nats-io/nats-server/pull/9019)) | not affected | They are not polled |
| 81 | No reconnect after an error during the compression handshake ([#8899](https://github.com/nats-io/nats-server/pull/8899)) | covered | There is no compression; a leaf connects again after any error: `TestLeaf_ReconnectsAndResendsInterest` |
| 82 | Older leaves refuse a hub with `no_advertise` ([#8949](https://github.com/nats-io/nats-server/pull/8949)) | not affected | The broker does not read `leafnode_urls` |
| 85 | Hubs refuse cluster names with tabs or line breaks (no pull request named) | open | The broker sends `server_name` as its cluster name and accepts white space in it, which nats-server refuses at the start: issue to be opened |
| 86 | Which side records the remote account (no pull request named) | not affected | Only hubs read what the broker sends |
| 89 | Retained messages are stored asynchronously ([#8801](https://github.com/nats-io/nats-server/pull/8801)) | not affected | They are stored in this broker, never over a leaf connection |

Out of scope, by what they are about:

- building nats-server, and its dependencies: 1, 2 (#9020), 3 (#9020), 4 (#9041), 5 (#9041), 6 (#9041)
- reloading the configuration: 10 (#8999), 24 (#8932), 30 (#8992), 32 (#9012), 55 (#8927)
- OCSP: 8 (#9014), 11 (#9014), 33 (#9015), 34 (#9014)
- clusters, Raft, routes and gateways: 19 (#8988), 41 (#8894), 56 (#8930), 59 (#8954), 60 (#8963), 63 (#8961), 64 (#8972), 70 (#8942), 71 (#8942), 73 (#8974), 74 (#8942), 83 (#8942), 87 (#8899), 88 (#8902)
- hubs of leaf connections: 84 (#8980)
- memory storage: 18 (#8979), 42 (#8900)
- compression and encryption: 50 (#8920), 62 (#8958), 68 (#8942)
- schedules, counters and batches: 44 (#8907), 45 (#8907), 46 (#8907), 65 (#8942), 66 (#8942)
- JetStream domains for mirrors and sources (`js_api_reply_v2`): 75 (#8973)
- auth callout: 29
- activation tokens, and account updates through the resolver: 31 (#9013), 35 (#8866), 36 (#9016)
- monitoring: 79 (#8968), 80 (#8985)

## 2.15.3 and earlier

The broker was written against the behavior of 2.15.3, which the conformance suite checks. Its
release notes, and those before it, have not been gone through entry by entry.
