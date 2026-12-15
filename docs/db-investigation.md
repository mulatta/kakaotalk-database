# Database investigation and implementation priorities

## Evidence boundaries

Investigated on 2026-10-18 (Asia/Seoul). See [schema and capture method](db-schema.md).
All local queries ran on the already-decrypted private snapshot, never the
original container. The plaintext snapshot's SHA-256 matched before and after
the aggregate investigation. No messages were sent, edited, deleted, marked read,
or downloaded. No new device was registered.

Labels used below:

- **Observed**: query or structural inspection of this snapshot.
- **Reported**: a public implementation/research record at a pinned revision;
  not a locally reproduced app transition or a universal protocol guarantee.
- **Decision**: recommended reader behavior, not a discovered app contract.
- **Open**: requires more evidence, often a controlled before/after capture.

Counts describe this snapshot only. No identifiers, names, bodies, URL values,
keys, or raw payloads are committed. Aggregate queries, payload parsing and
duplicate-key comparisons were performed privately on the plaintext copy.

The focused follow-up on pending replacement, stored edits/deletions and polling
recovery limits is in [observer-limits.md](observer-limits.md). It includes
feed-to-target correlations, synthetic WAL counterexamples, and a live
self-chat experiment covering send, offline failure and resend, edit,
delete-for-me, observer restart and changes made on another device while the
app was stopped.

## Priority and completion matrix

| Priority | Area | Established in this pass | Still open |
|---|---|---|---|
| P0 | Identity and send state | Storage PK, sentinel distinctions, observed statuses | Pending/ack/failure transitions and status enum |
| P0 | Edits and deletions | Retained deleted content, revisions, separate system feeds | Local-only deletion, hiding, live transition parity |
| P0 | Sender/room scoping | Composite profile identity, real missing lookups | Multi-profile selection and ambiguous room handling |
| P1 | Message metadata/reactions | Legacy counters and current aggregate structure | Actor attribution, revision/removal lifecycle |
| P1 | Replies | Quote fields versus attached body fields | Media replies, threads, missing/deleted source behavior |
| P1 | Cards and supplement | Shape families, quick replies, thread/opaque metadata | Arbitrary layouts, payload semantics and link roles |
| P1 | Duplicate JSON fields | 515 repeated fields with equal decoded values | Strict equality/canonicalization policy and future conflicts |
| P2 | Resource-backed media | Direct URL versus resource-reference forms | Resource resolution, large media and expiry transitions |
| P2 | Type 1999 | Empty authorless rows and boundary pattern | Exact numeric-type-to-native-model correspondence |

"Established" never means complete app parity. The implementation should retain
explicit unknown/unsupported states rather than coerce them into text or media.

## P0: message identity, ordering and send state

### Observed

- Storage PK: `(chatId, logId, msgId)`.
- No duplicate `(chatId, logId)` groups in this static sample. This does not
  justify dropping `msgId` from storage identity or assuming a send never moves
  to a new key.
- Twenty positive `logId` values occur in more than one room. Excluding type
  1999 removes all such collisions in this sample. Server-log global uniqueness
  still is not a documented contract; use room-scoped logical identity.
- No `logId = Int64.max` row was present at this stopped-app capture.
- Nineteen `msgId = Int64.max` rows exist, all type 1999. Do not conflate a
  `msgId` sentinel with a `logId` sentinel.
- `msgId = 0` is common in ordinary stored messages, not just internal rows.

Observed status values, without invented labels:

| status | Rows |
|---:|---:|
| 1 | 15,141 |
| 2 | 63 |
| 3 | 100,619 |
| 4 | 1,135,408 |
| 5 | 16,670 |
| 7 | 11 |

`scope` values 1, 2 and 3 also occur. Their complete local-storage meaning is
not established. Neither `status` nor `scope` should be mapped to sent/received,
visible/hidden, or success/failure solely from these frequencies.

**Reported:** kakaocli [PR #17] reports a pending-send `logId = Int64.max` that
can permanently poison a maximum-ID cursor. The fix was proposed, not merged in
the inspected kakaocli baseline. This snapshot neither reproduces nor refutes
that transient state.

### Decisions

1. Keep raw storage keys and raw state fields. Use `(chatId, logId)` only as a
   candidate confirmed-log identity after filtering known internal/sentinel rows.
1. Separate observed maximum, application-delivered cursor, and unresolved
   history boundaries. An empty poll or unavailable history is not permission to
   advance the delivered cursor.
1. Use `i64` for IDs. Decode JSON payload integers exactly, never through
   `f64`. Decide an external JSON ID representation explicitly before exposing
   an API.
1. Preserve ordering uncertainty: nonconsecutive IDs alone do not prove loss.

### Open experiment

On a disposable self-chat, capture before send, while pending if observable,
after acknowledgement, on failure, and after restart. Match synthetic test
messages without logging secrets; compare complete keys, fields, insertion,
update and removal. Do not trigger a failure or resend automatically.

## P0: edits, deletions and existing-row changes

### Observed

- 15,967 rows have the historical deletion bit `0x4000`.
- Of these, 15,858 retain nonempty `message` and 14,927 retain `attachment`.
  **Deletion-marked rows can still contain the original private content.**
- 420 rows have positive `revision`: 404 without the deletion bit and 16 with it.
  Positive revisions occur in text, replies and several emoticon types, not just
  plain text. This is a state observation, not an edit-transition experiment.
- System-event JSON is stored in **`message` for type 0**, not necessarily in
  `attachment`. The snapshot has 15,953 feed-type-14 records with a target
  `logId`, and 474 feed-type-25 records with target `logId` and `targetRevision`.
- Other feed types include 13 and 26 with target IDs. Their presence does not
  authorize interpreting them as edits or replies. Message type 26 and
  `message.feedType = 26` are different namespaces.

**Reported:** mooo [edits/deletions] describes deletion-for-everyone as marking a
stored target with `0x4000` while retaining text. It describes applying an edit
only for a higher revision, and feed types 14/25 as deletion/edit signals.
Its controlled account records include offline changes recovered later. These
records corroborate the snapshot shape, but are not a local replay here.

### Decisions

- Check deletion/hiding policy **before** exporting text, attachments, reply
  previews, or raw error dumps. Never resurrect retained deleted content.
- A new-row-only `logId > cursor` stream is insufficient for updates to an
  existing target. Interpret system feeds and re-read affected stored targets.
- Keep event position distinct from target position: the feed has its own
  storage/log identity, and its JSON names the affected target.
- Track type/state/revision changes, not revision alone; a deletion may not be
  an ordinary text edit. Local-only row removal needs separate reconciliation.
- Unknown feed types stay typed-but-uninterpreted, not human text.

### Open experiment

With separate approval, compare self-chat text edit, captioned-emoticon edit,
delete-for-everyone, delete-for-me, unavailable target and restart recovery.
Also establish whether hidden/blinded and thread messages require separate
visibility rules. Public protocol request statuses are not local `status` enums.

## P0: rooms, senders and profiles

### Observed

- `NTChatRoom` PK is `(chatId, linkId)`; no repeated chat ID across link scopes
  appeared in this sample. Preserve the composite key regardless.
- `NTUser` PK is `(userId, linkId)`; one user ID does occur in multiple scopes.
- `NTMultiProfile` has one row; its PK includes `profileId`, `userId`, `linkId`.
  A row count does not establish which profile the UI chooses.
- Across 8,823 distinct positive-author/room pairs, 109 have no stored room and
  284 have no matching user under the room's `linkId`. A missing name is not
  necessarily a query bug and does not authorize using another profile.
- All 760 nonnull `displayMemberIds` values inspected decode as plist lists.
  These are suitable for a provisional participant-name label, not proof of a
  literal room title or a complete authoritative roster.

### Decisions and gaps

Join sender by `authorId` and the selected room's `linkId`; retain null when
scope or profile is unavailable. Do not pick an arbitrary first row or fall
back from an open-chat profile to a global contact without evidence. Nicknames
are display metadata, not identity.

Room-label candidates are custom `NTChatMeta` type 3, `chatName`, `NTOpenLink`
name, direct partner, and participant synthesis. Keep the label's source.
The exact UI priority and profile/view selection still require controlled
renaming, multi-profile and open-chat observations.

mooo [group profiles] distinguishes MEMBER, HTTP profile, cached and missing
results; even empty versus absent fields have different effects in some paths.
Those network semantics do not justify adding profile requests to this local
reader or translating a missing row into a confirmed name/avatar clear.

## P1: message metadata and reactions

### Observed

`NTChatLogMeta` PK is `(logId, chatId, type)`. Its type namespace is **not** the
message type namespace.

- Type 1: 27,643 rows, with JSON objects keyed by selections `1` through `6` and
  integer counter values, including empty objects.
- Type 2: 1,962 rows, with `content.rx[]`. Entries have `k` (integer), `o`
  (string), `c` (integer), and usually `a` (object).
- `extra.my` is an integer where present; other extra fields remain opaque.
  No global meaning is inferred for every extra value.

**Reported:** mooo [replies/reactions] identifies legacy reaction counts and the
current aggregate form. It distinguishes aggregate entries from actor lists;
actor attribution uses separate reads in that protocol client. Item ID `o` is
not interchangeable with a legacy reaction selection number.

### Decisions and gaps

A local reader can emit an aggregate reaction update without inventing who
reacted. Reconcile metadata by `(chatId, logId, metadataType)` and its own
revision, separately from message revision. Establish how cancel/removal,
empty snapshots, unknown metadata kinds and retained/deleted targets behave.
Do not enable server requests merely to fill missing actor identities.

## P1: quoted messages versus reply-body attachments

### Observed

Among 30,449 type-26 rows:

- 20,098 include source link scope.
- 5,633 include `attach_type`, but only 258 include `attach_content` (objects).
- 170 set `attach_only` to true.

Therefore `attach_type` alone is not proof that nested content is available.
`src_*` describes quoted context; it must not become a new attachment or a
second independently authored message.

**Reported:** mooo [group replies] describes displaying a quote from embedded
`src_*` fields without fetching an absent source. It distinguishes reply text
from quote preview and documents different thread behavior on the Mac UI.

Preserve source identity/type, quote preview and reply body separately. Never
fetch a source automatically or equate `src_type` with the enclosing message
kind. Test missing/deleted sources, media replies, attachment-only replies,
reply-of-reply, and thread UI behavior before promising parity.

## P1: cards, supplement and duplicate fields

Card classification now distinguishes fixed Feed/List/Commerce/Carousel labels,
notification, layout, quiz and catalog structures. Structural labels are not a
complete layout specification. Title/button extraction for one Feed shape is
not a general card normalizer. A URL in a button or preview is not necessarily
a downloadable attachment.

Supplement is separate: quick-reply structures, thread context, opaque message
identifiers, plugin references and arbitrary `data` exist. Do not print their
values or silently treat an uninterpreted data object as understood.

Duplicate-field follow-up found 514 text attachments repeating `type` and one
emoticon repeating `emoticonItemPath`. The compared decoded values were equal;
there was no observed conflicting-value case. This corrects an overly broad
interpretation of the strict parser's findings: these are not 515 broken JSON
syntax records. The current external prototype still flags duplicates instead
of silently applying last-value-wins. A future permissive rule needs explicit
JSON-type-aware equality, diagnostics and tests for unequal/nested duplicates.

Remaining card/supplement cases need path/type inventories and synthetic fixtures,
not speculative expansion of every short key into an English word. Unknown
layout components and nested attachments should remain explicit.

## P2: media/resource variants

Ordinary direct-URL file/media forms, parallel arrays for type-27 albums, and
relative emoticon paths are distinct. Missing/null, absent fields and mismatched
parallel arrays require separate handling.

mooo [multi/large media] distinguishes resource-only albums and types 28/29
from ordinary direct-URL video/file forms. Its [SHIP redirect] research maps
photo `rsc`, `rt`, and upload-hash handling to resource key, resource type and
`hfac`. That establishes a photo-chain lead, not a generic resource resolver for
all types. Local samples also carry `rsc/rt/hfac` alongside full URLs, so the
presence of those fields alone does not mean the URL is unusable.

One user-approved ordinary file download was previously verified by size and
SHA-1. It is not acceptance evidence for other media kinds, expired links,
large files or resource-only resolution. **No download was performed in this
investigation.** Downloading and classification remain separate capabilities.

## P2: internal type 1999 and history gaps

Earlier structural analysis found 8,238 authorless, contentless rows. Of these,
8,197 have the next stored message's timestamp and 8,212 have
`logId = next.prevId + 1`. This is strong boundary-marker evidence, not proof of
a human sender or deleted-message content.

New corroboration: mooo [continuity] describes the official Mac loss-mark
factory creating a synthetic stored boundary at `prevId + 1`, and removing
markers as history is recovered. The report does not by itself establish that
this snapshot's numeric type 1999 is exactly that native class. Keep the
interpretation as corroborated, not confirmed. Nonconsecutive ordinary IDs
alone do not prove missing history.

## Reader plan and acceptance gates

Before presenting a reliable stream:

1. Use SQLCipher directly with a verified binding and read-only connection.
   `PRAGMA cipher_version` must report SQLCipher, not silent system SQLite.
1. Keep connections open but transactions short. Read message/state/profile
   data from a consistent short snapshot; do not keep a read transaction across
   sleep or downstream delivery.
1. Separate insertion discovery from updates/removals. File/WAL notifications
   or `PRAGMA data_version` can be change hints, not row-level CDC or proof that
   a specific mutation occurred. A timestamp lookback is bounded best effort,
   not complete edit/delete detection.
1. Use an application-owned state store (XDG paths), never add indexes, triggers,
   migrations or checkpoints to KakaoTalk's database.
1. Commit delivery state only after the selected delivery contract succeeds.
   A stdout write is not a downstream durable acknowledgement. Define restart,
   replay, backpressure and failure behavior explicitly.
1. Keep unknown kinds and unsupported changes visible as redacted diagnostics.
   Do not emit raw payloads or silently advance past an uninterpretable boundary.

The P0 experiments below are **planned, not executed**. Each needs a disposable
self-chat/test account and explicit approval for the native action. Do not
repeat an ambiguous send, edit or delete automatically.

| Experiment | Compare before/after | Acceptance question |
|---|---|---|
| Send and acknowledge | Complete PK, status, IDs, row insertion/removal | How does pending become confirmed? |
| Failure/restart | Same fields, pending retention | Which status/state is safe to emit? |
| Text/emoticon/reply edit | Target revision/content plus type-0 feeds | How are existing rows and feed targets reconciled? |
| Delete for everyone | Raw type, retained payload, target/feed IDs | Can downstream content be safely redacted? |
| Delete for me / hide | Row removal, scope/status, other-device behavior | Is local absence authoritative or only local visibility? |
| Rename/profile switch | Room/user composite keys, names, multi-profile | Can a name update be distinguished from wrong scope? |
| Reply/thread action | `src_*`, `attach_*`, `threadId`, scope | What is quote, body, thread, and attachment-only? |
| React/add/cancel | Both metadata types and revisions, deleted targets | What can be asserted without actor lookups? |
| Pause/restart/history | New logs, markers and existing-row changes | What replay/loss guarantee can the local reader make? |

## References

All mooo links are pinned at `1f1419d08dd961de8b6b671302692a6ceebaf9e9`.
Research notes contain scoped static, synthetic and owned-account evidence;
none is an official Kakao contract. Where a note has older and newer sections,
use only the scoped claim cited here, not a blanket parity assertion.

[continuity]: https://github.com/frrad/mooo/blob/1f1419d08dd961de8b6b671302692a6ceebaf9e9/research/message-continuity.md
[edits/deletions]: https://github.com/frrad/mooo/blob/1f1419d08dd961de8b6b671302692a6ceebaf9e9/research/bridge/GROUP-EDITS-DELETIONS.md
[group profiles]: https://github.com/frrad/mooo/blob/1f1419d08dd961de8b6b671302692a6ceebaf9e9/research/bridge/GROUP-MEMBER-PROFILES.md
[group replies]: https://github.com/frrad/mooo/blob/1f1419d08dd961de8b6b671302692a6ceebaf9e9/research/bridge/GROUP-REPLIES.md
[multi/large media]: https://github.com/frrad/mooo/blob/1f1419d08dd961de8b6b671302692a6ceebaf9e9/research/multi-large-media.md
[pr #17]: https://github.com/silver-flight-group/kakaocli/pull/17
[replies/reactions]: https://github.com/frrad/mooo/blob/1f1419d08dd961de8b6b671302692a6ceebaf9e9/research/replies-and-reactions.md
[ship redirect]: https://github.com/frrad/mooo/blob/1f1419d08dd961de8b6b671302692a6ceebaf9e9/research/bridge/SHIP-REDIRECT.md
