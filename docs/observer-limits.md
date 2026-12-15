# Send state, existing-message changes and recovery limits

Follow-up investigation, 2026-10-18 (Asia/Seoul). This narrows the first three
priorities in [db-investigation.md](db-investigation.md). The live self-chat
experiment of 2026-12-15 is recorded in
[Controlled self-chat experiment](#controlled-self-chat-experiment).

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

## Controlled self-chat experiment

Run on 2026-12-15 (Asia/Seoul) against KakaoTalk Mac 26.10.0 while the app was
running. The user performed each action by hand in the self-chat room, once,
with text starting `KKP-TEST`. A private probe read the live encrypted DB
read-only every 0.25 s and recorded row diffs for that room's latest 200
messages, its `NTChatLogMeta` rows and its `NTChatRoom` positions. Bodies other
than the synthetic texts were reduced to length and hash. No identifiers or
logs are committed.

### Send

- The message row appeared once, already carrying its final positive `logId`
  and a positive `msgId`, with `status = 1`. No `logId = Int64.max` row and no
  second row were seen at 0.25 s resolution. The offline send below shows that
  a pending row does exist; online it lasts less than one poll.
- `NTChatRoom.lastLogId`, `lastUserLogId` and `lastMChatLogId` moved to the new
  log in the same poll. `lastSeenLogId` and `lastSyncLogId` followed about 7 s
  later.
- For the first message, `status` changed from 1 to 4 and `sentAt` moved by one
  second, about 8 s after insertion. The second message received the same room
  position updates but stayed at `status = 1` until it was deleted. Status 4
  therefore does not mean "synchronized" on this evidence alone.

### Edit

- The target row was updated in place: same storage key, new `message`,
  `revision` 0 to 1.
- `extra` gained `modifyHistory`. After one edit it held `initMessage` (the
  original text). After a second edit it held `initMessage`, `lastRevision`
  and `lastMessage` (the previous version). Intermediate versions beyond these
  two are not retained in this field.
- A type-0 row with `subType = 25`, `status = 5`, `msgId = 0` and a new
  positive `logId` appeared in the same poll as the target update. Its
  `message` JSON was `feedType = 25`, the target `logId`, `targetRevision`
  equal to the new target revision, and `hidden = true`. This confirms the
  feed-25 edit reading from the static correlation.
- `NTChatRoom.lastLogId` did not move to the feed row.

### Delete for me

The self-chat offers only "delete for me"; delete-for-everyone was not
available and was not tested.

- The row was not removed. Its `message` stayed stored and readable.
- Only `status` changed, from 1 to 2. No `0x4000` bit, no revision change and
  no feed row appeared. The 63 status-2 rows in the static snapshot fit this
  reading.
- `NTChatRoom.lastUserLogId` and `lastUpdatedAt` reverted to the previous
  visible message.

### Observer stopped, then restarted

The probe was stopped, the earlier message was edited a second time, and the
DB was read again. The new feed-25 row had a `logId` above the last position
seen before the stop. Reading from that position found it, and re-reading its
target returned the current text and `revision = 2`. The room's `lastLogId`
still named the deleted-for-me message, so room positions alone did not reveal
the edit.

### App stopped, changes made on another device

With the probe running, the Mac app was quit. On the user's phone, in the same
self-chat, a new message was sent and edited once, and the earlier message
(already deleted-for-me on the Mac) was edited a third time. The Mac app was
then started without opening the room.

- The new message arrived as one row already in its edited state:
  `revision = 1`, the edited text, `status = 4` and no `extra`. The original
  text never reached the Mac DB, so the observer cannot recover it.
- Its `msgId` came from a different range than Mac-sent messages. `msgId` is
  a per-client value, not a cross-device identity.
- Two feed-25 rows arrived about 1.3 s after the new message, one for each
  edit, with their own increasing `logId` values.
- `NTChatRoom.lastLogId` and `lastSeenLogId` jumped to the newest feed position
  in the same poll as the new message row, before the feed rows existed. A
  room position can run ahead of the rows it names.
- The deleted-for-me message received the remote edit: new text, `revision = 3`
  and an updated `modifyHistory`. Its `status` stayed 2, so it stays hidden on
  the Mac. Its `contentFlag` changed from 100 to 0; the meaning is unknown.
- An existing feed row's `sentAt` moved by one second during the sync.
  Timestamps of stored rows are not immutable.

### Send while offline, then manual resend

With the Mac's network off, one message was sent. The app showed a popup about
a temporary or network failure. The network was turned back on and, after
about 50 s with no automatic retry, the user pressed resend once.

- The send inserted a pending row: `logId = Int64.max`, `prevId = 0`,
  `status = 0`, `readAt = 0`, a fractional `sentAt`, a new positive `msgId`.
- About 1.6 s later its `status` changed from 0 to -2. Nothing else changed
  while it stayed failed, including after the network returned.
- Resend set `status` from -2 to 0. About 0.3 s later the pending row was
  deleted and a new row inserted in the same poll: real `logId`, `prevId` of
  the previous room log, the **same `msgId`**, `status = 1`, the resend time as
  `sentAt`.
- `NTChatRoom` positions moved only with the confirmed row.

Confirmation is a replacement across storage keys, not an update of the
pending row, as the mooo traces reported. Within one room, `msgId` links the
pending and confirmed rows. Observed send states are 0 (pending), -2 (failed)
and 1 (sent from this Mac).

### Delete for everyone, static audit of one group room

The self-chat cannot delete for everyone, so this was not performed live.
Instead the same probe counted existing rows in one seven-member group room
where members had deleted many messages for everyone. Only counts were read.

- 13,284 rows carry the `0x4000` type bit and 13,284 feed-14 rows exist.
  Every feed names a distinct stored target that carries the bit; none is
  missing. Every feed has a later `logId` than its target.
- Every deleted row still holds its content: text, attachment or both. Six
  were edited before deletion and still hold `extra.modifyHistory`.
- Deleted targets keep their `status` (1, 3 or 4). Deletion for everyone does
  not use `status = 2`, which marked delete-for-me above.
- Feed-14 JSON has `feedType`, `logId`, `hidden = true` and `byHost`. In this
  room `byHost` is always false and the feed author always equals the target
  author: members deleted only their own messages.
- The longest gap from send to delete was just under 24 hours.

### Live delete for everyone and status 3 versus 4

In the same group room, with the Mac app running and the room closed, the user
sent one short message from the phone and deleted it for everyone about 20 s
later.

- The message arrived with `status = 3`. `lastLogId`, `lastUserLogId` and
  `lastMChatLogId` moved with it; `lastSeenLogId` did not.
- The deletion landed in one poll: the target's `type` gained `0x4000`, its
  `extra` changed from null to `{"byHost": false}`, and a feed-14 row was
  inserted. The body stayed stored.
- Opening the room on the Mac moved `lastSeenLogId`, `lastSyncLogId` and
  `lastMChatLogId` to the feed row. No message `status` changed. This alone
  says little: the only new message was the user's own, which is never
  unread, and no other unread message existed before opening.
- Status 3 still does not mean "currently unread". After opening, every row
  lies at or before `lastSeenLogId`, yet the room keeps thousands of status-3
  rows, 1,454 of them authored by the user.

Across this room, rows with status 3 and 4 form 992 contiguous runs in log
order rather than an even mix. A message that reached the Mac while the app
was running arrived as 3. Messages that the app fetched at startup after
being quit, in the self-chat test above, arrived as 4. A working reading is
that 3 marks live delivery and 4 marks catch-up sync. It is not confirmed,
and it does not explain the first Mac-sent message moving from 1 to 4.

### Consequences

- Hide a row when `type & 0x4000` is set or `status = 2`, and drop its
  `message`, `attachment` and `extra` from any export.
- Exclude `logId = Int64.max` rows from the insertion cursor. Report pending
  and failed sends separately, if at all, keyed by `(chatId, msgId)`, and drop
  them when a confirmed row with the same `msgId` appears.
- An insertion cursor plus feed-25 handling recovers edits made while the
  observer is stopped, as long as the feed row is retained.
- A cursor must come from rows actually read, not from `NTChatRoom` positions,
  which can name rows not yet written.
- Changes made while the app is offline arrive collapsed: only the state at
  sync time is stored, plus one feed row per edit.
- A remote edit to a locally hidden message keeps it hidden. The reader must
  apply the edit without un-hiding the row.
- Delete-for-me creates no new position. Detecting it requires re-reading
  `status` of already delivered rows.
- `extra.modifyHistory` holds earlier message text. Export filtering must cover
  it in addition to deletion-marked and status-2 rows.

## What needs a controlled native experiment next

The remaining priority is not more name guessing from static rows. It is a
small approved experiment with before/after captures. Items 1, 2, 4, 5 and 6 were
done in the self-chat experiment above.

1. Send one synthetic self-chat text; compare pending and confirmed storage
   keys, status and echo behavior. If pending is too brief to observe, record that
   limitation rather than inducing a failure without permission.
   Done, including one offline failure and manual resend.
1. Edit it once; compare target, revision and event/feed rows.
1. Delete another synthetic message for everyone; verify retained data and feed.
   This needs a room with another participant, because the self-chat lacks it.
   Done once in a group room, from the phone; see above.
1. Separately test delete-for-me; distinguish removal from hiding/state changes.
1. Stop the observer while the app remains active, perform one approved change,
   then restart the observer to test retained-state recovery.
1. Separately stop the app and change content from another authorized device;
   this tests app synchronization, not just observer restart. Opening the room
   can affect read state and requires separate agreement.
1. Find what moves a sent message from `status = 1` to 4, and confirm
   whether 3 and 4 mean live delivery and catch-up sync.
1. Find what `contentFlag` 100 and 0 mean.

Each mutation should be recorded once and confirmed before proceeding. No
automatic retry or manipulation of production messages is authorized here.
Use only disposable synthetic content; never publish private snapshot files.

## Pinned public references

[continuity trace]: https://github.com/frrad/mooo/blob/1f1419d08dd961de8b6b671302692a6ceebaf9e9/research/message-continuity.md
[direct-upload trace]: https://github.com/frrad/mooo/blob/1f1419d08dd961de8b6b671302692a6ceebaf9e9/research/bridge/SHIP-REDIRECT.md
[edit/delete trace]: https://github.com/frrad/mooo/blob/1f1419d08dd961de8b6b671302692a6ceebaf9e9/research/bridge/GROUP-EDITS-DELETIONS.md
[photo trace]: https://github.com/frrad/mooo/blob/1f1419d08dd961de8b6b671302692a6ceebaf9e9/research/bridge/GROUP-PHOTOS.md
[read-state trace]: https://github.com/frrad/mooo/blob/1f1419d08dd961de8b6b671302692a6ceebaf9e9/research/read-state-notiread.md
