# Send state, existing-message changes and recovery limits

Follow-up investigation, 2026-10-18 (Asia/Seoul). This narrows the first three
priorities in [db-investigation.md](db-investigation.md). It does not report a
live send/edit/delete experiment against the user's account.

## What "existing-message modification/deletion" means

Yes: the second priority concerns a message that is already stored or delivered.
There are multiple distinct things to detect:

1. The target row's text, attachment or revision changes.
1. The target acquires a deletion/hiding state while its content stays stored.
1. A separate system feed records an action against that target.
1. A row disappears locally. This is not, by itself, proof of delete-for-everyone;
   local deletion, pruning, room removal and resynchronization must be separated.

The feed's message/log identity is not the target's identity. A reader that
looks only for a new `logId` on ordinary text rows cannot implement all four.

## Evidence sources and scope

- **Local observation:** the same private stopped-app snapshot as the schema
  document. New work used read-only connections to that plaintext copy. Only
  metadata, counts and structural relationships were retained publicly.
- **Reported native behavior:** mooo at
  `1f1419d08dd961de8b6b671302692a6ceebaf9e9`, a private-source-derived research
  client. Its Mac 26.8.0 findings are not automatically parity for the unrecorded
  build that produced our snapshot.
- **Synthetic experiment:** eight SQLite WAL fixture tests, created in temporary
  directories outside this repository. They establish limits of polling
  algorithms, not KakaoTalk's exact schema transitions. The private test artifact
  is `test_observer_limits.py`; it contains generated data, not real app rows.
- **Not performed:** app interaction, account enrollment, deliberate network
  faults, outgoing message/edit/delete/read requests, or attachment downloads.

## 1. Pending send to confirmed or failed

### Stronger reported contract

mooo's [read-state trace] says the incoming MSG persistence path stores a received
message and removes the matching pending message when the echo belongs to the
local account. Its [photo trace] says COMPLETE replaces the pending message with
the returned server chat log. Its [direct-upload trace] separately describes
looking up the pending message by chat ID/msg ID, transferring local media,
and deleting the pending entry after accepting the returned log.

This is important: a successful send may be **replacement across storage keys**,
not merely `UPDATE status` on an unchanged row. The different media/send paths
must not be collapsed into one universal callback sequence.

The same research reports failed/cancelled photo sends recording an error and
being marked failed, with a manual resend path. Its numeric failure description
must not be assigned blindly to the local SQL `status` column: that field's enum
has not been recovered or exercised here. A protocol response status, UI error,
room transient status and `NTChatMessage.status` are different namespaces.

### Local cross-check

Status 1 rows in this snapshot are self-authored, but statuses 3 and 4 each occur
for both self and other authors; status 5 also includes both. Therefore even a
send/receive distinction cannot be safely assigned just by comparing one status
value with the current author. These correlations do not establish pending,
acknowledged, failed, invisible or read states.

No pending `logId = Int64.max` was captured. The nineteen `msgId = Int64.max`
rows belong to type 1999 and are not evidence of nineteen pending sends.

### Implementation consequence

- Keep a storage-row identity and a confirmed logical-log identity separate.
- Exclude known pending-log sentinels from confirmed maxima.
- Observe disappearance of a pending row and appearance of a confirmed row
  without emitting the same send twice. Do not fabricate that correlation from
  text equality or a timestamp; chat/msg identity needs real transition evidence.
- Do not drop all rows having an undocumented status value.
- Exact numeric state transitions remain a **live experiment gate**.

## 2. Existing-message edits and deletions

### Local feed-to-target correlation

The event JSON was parsed in `message` of type-0 rows and joined to the target
by `(feed.chatId, feed.message.logId)`, not by treating the event's own `logId`
as the target.

| Feed | Events | Missing local target | Target has deletion bit | Target has positive revision |
|---|---:|---:|---:|---:|
| 14 | 15,953 | 2 | 15,951 | 16 |
| 25 | 474 | 0 | 16 | 474 |

All 474 feed-25 targets have `revision >= targetRevision` from the feed. All
matched targets in these two groups have an earlier log position than their
feed. The snapshot is a final stored state: this does not prove operation order,
transaction atomicity or that the target's present contents are the first edited
version. Repeated edit feeds may refer to the same target.

The existing retained-content finding still applies: 15,858 deletion-bit rows
retain text and 14,927 retain attachment data. A body being readable is not
permission to display it.

### Public corroboration and remaining gaps

mooo's [edit/delete trace] describes a higher-revision edit applied to the stored
target, deletion setting `0x4000` while text remains, and separate feed-14/25
recovery records. This is consistent with our aggregate correlations.

Still not established locally:

- the exact persisted before/after transition for delete-for-me;
- hiding/blinding versus ordinary deletion, including open-chat moderation;
- whether every edit/delete reaches the local DB while its room is unopened;
- target/feed transaction ordering, visibility races, and unknown target behavior
  on this app build;
- whether pruning or app-driven resync can remove an observed target without a
  delete-for-everyone operation.

### Implementation consequence

New system feeds can be used as **invalidation hints** to re-read their targets.
Before emitting, reconcile current deletion/type/revision state, preserve event
and target IDs separately, and suppress retained deleted content. Unknown feeds
remain explicit. A missing target is a missing target, not invented text or a
confirmed global deletion.

This does not remove the need for existing-row and metadata reconciliation:
local-only changes or reaction changes may not create an ordinary new message
position. The reader must handle unsupported or unidentifiable changes without
silently advancing past them.

## 3. What restart recovery can and cannot guarantee

### Separately tracked state

A reliable observer needs at least these distinct concepts:

- an insertion/event cursor for positions already discovered;
- an application-owned version/presence baseline for existing objects;
- unresolved source-history intervals;
- an output delivery/acknowledgement position.

An observed maximum is not a durable delivery acknowledgement. A `logId` cursor
alone cannot describe an offline edit at a previous position. Reaction metadata
has its own object identity/revision and must not be treated as one global
monotonic metadata counter without evidence.

mooo's [continuity trace] implements server-side recovery using an authenticated
protocol client, plus durable commit boundaries. It can request history our
DB-only reader may never have. Its stronger recovery behavior must not be claimed
by copying its checkpoint design alone.

### Synthetic WAL counterexamples

All eight fixture tests passed, with no app DB involved:

| Case | Observed fixture result | Limit established |
|---|---|---|
| Pending `Int64.max`, then confirmed replacement | Naive maximum misses the later confirmed log; excluding the sentinel finds it | Do not let pending values move confirmed cursors |
| Edit, then set deletion bit on same log | New-log query returns nothing; re-reading sees body/revision/type changes and retained text | New-message polling alone is not update detection |
| Physically remove an observed row | Comparing presence sets sees removal | Absence does not identify why it disappeared |
| Insert an older log below cursor | New-log query misses it; snapshot comparison sees it | Backfill is distinct from new-message order |
| Hold a read transaction across writer commit | Reader sees old data until its transaction ends | Keep connections, not stale snapshots, across polls |
| Insert and delete between observations | Before/after row state is identical | Current-state polling cannot recover the vanished message |
| Restart, then inspect an earlier edited target | Same log position, changed row; a maximum-ID cursor returns nothing | Recovery needs stored version state or retained change feeds |
| Fixture boundary check | Only generated `messages` table exists in a temporary file | These are algorithm tests, not native behavior tests |

The sixth case is an information limit, not a tuning problem. A change signal
such as `PRAGMA data_version` or a file/WAL notification may tell us that commits
occurred, but it cannot reconstruct content absent from the current snapshot.
A larger lookback, shorter interval or persistent connection does not prove
complete capture of unobserved transient states.

### Defensible MVP contract

A DB-only MVP can promise observation of **supported retained local state**,
with documented polling/reconciliation coverage and replay behavior. It cannot
promise every server message, every intermediate edit, or exactly-once delivery
to an arbitrary stdout consumer.

For an MVP:

1. Use a persistent read-only SQLCipher connection and short consistent reads.
1. Poll confirmed insertions plus retained change feeds.
1. Reconcile tracked targets and reaction metadata with a private local baseline.
1. On restart, replay unacknowledged output and reconcile retained source state
   before moving the delivered boundary.
1. Surface missing history, missing targets and incomplete reconciliation as
   explicit limitations; never equate an empty poll with complete recovery.

The size/frequency of historical reconciliation, output acknowledgement contract
and retention limits remain design decisions. No full-history guarantee follows
from the existing one-snapshot evidence.

## What needs a controlled native experiment next

The remaining priority is not more name guessing from static rows. It is a
small approved experiment with before/after captures:

1. Send one synthetic self-chat text; compare pending and confirmed storage
   keys, status and echo behavior. If pending is too brief to observe, record that
   limitation rather than inducing a failure without permission.
1. Edit it once; compare target, revision and event/feed rows.
1. Delete another synthetic message for everyone; verify retained data and feed.
1. Separately test delete-for-me; distinguish removal from hiding/state changes.
1. Stop the observer while the app remains active, perform one approved change,
   then restart the observer to test retained-state recovery.
1. Separately stop the app and change content from another authorized device;
   this tests app synchronization, not just observer restart. Opening the room
   can affect read state and requires separate agreement.

Each mutation should be recorded once and confirmed before proceeding. No
automatic retry or manipulation of production messages is authorized here.
Use only disposable synthetic content; never publish private snapshot files.

## Pinned public references

[continuity trace]: https://github.com/frrad/mooo/blob/1f1419d08dd961de8b6b671302692a6ceebaf9e9/research/message-continuity.md
[direct-upload trace]: https://github.com/frrad/mooo/blob/1f1419d08dd961de8b6b671302692a6ceebaf9e9/research/bridge/SHIP-REDIRECT.md
[edit/delete trace]: https://github.com/frrad/mooo/blob/1f1419d08dd961de8b6b671302692a6ceebaf9e9/research/bridge/GROUP-EDITS-DELETIONS.md
[photo trace]: https://github.com/frrad/mooo/blob/1f1419d08dd961de8b6b671302692a6ceebaf9e9/research/bridge/GROUP-PHOTOS.md
[read-state trace]: https://github.com/frrad/mooo/blob/1f1419d08dd961de8b6b671302692a6ceebaf9e9/research/read-state-notiread.md
