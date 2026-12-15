# Observed KakaoTalk Mac database schema

## Scope and evidence

This is an observation of one local macOS KakaoTalk snapshot, inspected on
2026-10-18 (Asia/Seoul), not an official or complete KakaoTalk specification.
The app build was not recorded when the snapshot was captured. Do not infer
cross-version or Windows/mobile compatibility from these tables.

The app and the existing watcher were stopped before capture. Only ordinary
file reads touched the original: the DB and existing WAL/SHM/journal files were
copied with owner-only permissions, and their SHA-256 hashes matched before and
after inspection. SQLCipher connected only to the disposable copy. Compatibility
mode 3 opened it; both the decrypted encrypted-copy view and the exported plaintext
copy passed `PRAGMA integrity_check`. The snapshot contains 19 tables and no
declared foreign keys. Relationships below are logical joins, not enforced FKs.

Private snapshots, account/device identifiers, message excerpts, URLs, media
keys, tokens, and raw payloads are deliberately not in this repository. The
column/index inventory was generated from `sqlite_master`, `table_info`,
`index_list`, and `index_info`; it contains no application rows.

## Main relationships and identity boundaries

```text
NTChatContext.userId                         local account identity
NTChatMessage.chatId  -> NTChatRoom.chatId    room lookup, with scope validation
NTChatMessage.authorId -> NTUser.userId       sender lookup, with room.linkId
NTChatRoom.linkId     -> NTOpenLink.linkId    open-chat metadata
NTChatMeta.chatId     -> NTChatRoom.chatId    room-level metadata (type-specific)
NTChatLogMeta.(chatId, logId)                 message-level metadata (type-specific)
```

Do not collapse a composite identity just because one component happens to be
unique in a sample. Message storage PK is `(chatId, logId, msgId)`, room PK is
`(chatId, linkId)`, and user PK is `(userId, linkId)`. The message table has no
`linkId`; a room/profile resolution policy is needed instead of a global user
join or an arbitrary first room row. `NTMultiProfile` adds a separate profile ID.

## Message and payload boundaries

- `message`: text body, not the whole message model.
- `attachment`: JSON with message-type-specific data, including media, cards,
  mentions, link previews, quoted messages, and nested attachments.
- `supplement`: a separate JSON envelope observed with quick replies, thread
  context, opaque identifiers, plugin references, and other data.
- `extra`: additional persisted data; its complete meaning is not established.
- `localFilePath`: recorded local path; its presence is not proof a file exists
  or that the current process has permission to read it.
- `status`, `subType`, `contentFlag`, `revision`, `scope`, `prevId`, and `msgId`
  require lifecycle interpretation, not guesses from their names.
- Ordinary `sentAt` is consistent with Unix seconds. Do not reuse that unit for
  attachment expiry: ordinary file `attachment.expire` is milliseconds, while
  the observed signed URL's `expires` parameter is seconds.
- `readAt` and `sentAt` are declared `INTEGER` but some rows store them as
  `REAL` with a fractional part: about one row in five for `readAt`, and about twenty
  rows for `sentAt`, on confirmed rows as well as pending ones. Every
  other `INTEGER` column of `NTChatMessage` holds only integers. A reader that
  expects integers must cast these two columns.

`logId = 9223372036854775807` has been reported as a pending-send placeholder in
kakaocli's upstream PR #17. Exclude it from confirmed-message cursors; that
upstream report is not proof of every local state transition. Historical
node-kakao interprets type bit `0x4000` as deletion. Preserve the raw type and
keep flagged rows out of normal output until deletion policy is established.

Type 1999 in this snapshot has no message/attachment/supplement/extra and uses
`authorId = 0`. Its boundary-like ID/time relationships suggest an internal
history-gap marker, but its exact app semantics remain unverified. It is not
an empty JSON attachment and must not be invented into a human message.

## Index implications

`NTChatMessage` has a global `logId` index and several `chatId`-leading indexes,
but **no `sentAt` index**. The previous overlap query using
`logId > cursor OR sentAt >= cutoff` planned an index scan; a timestamp-only
lookup planned a full table scan. Separate branches may choose different plans
but do not create the missing timestamp index. Do not add indexes to the app's
original DB to make an external reader faster.

Persistent read-only connections with short read transactions are a candidate
for the reader; repeatedly opening SQLCipher also repeats its key
setup. Performance and delivery guarantees need measurement, not schema claims.

## Table inventory

`PK n` is the column's ordinal in its table's primary key. `NN` reflects the
reported `notnull` bit, not a stronger inference about SQLite rowid PK behavior.
Default expressions are omitted. Index columns are listed in declaration order;
`<expression>` denotes an expression slot if present.

### `NTBookmark`

| Column | Declared type | PK | NN |
|---|---|---:|:---:|
| `chatId` | `INTEGER` | 1 | yes |
| `linkId` | `INTEGER` | 2 | yes |
| `logId` | `INTEGER` | 3 | yes |
| `type` | `INTEGER` | | yes |
| `displayName` | `TEXT` | | |
| `extra` | `TEXT` | | |
| `createAt` | `INTEGER` | | |

Indexes:

- `idx_NTBookmark`: (`chatId`, `logId`, `type`); non-unique.
- `sqlite_autoindex_NTBookmark_1`: (`chatId`, `linkId`, `logId`); unique.

### `NTCalendar`

| Column | Declared type | PK | NN |
|---|---|---:|:---:|
| `calendarId` | `TEXT` | 1 | |
| `calendarType` | `INTEGER` | | |
| `name` | `TEXT` | | |
| `color` | `TEXT` | | |
| `alarmMinInfo` | `TEXT` | | |
| `alarmMinAllDayInfo` | `TEXT` | | |
| `displayIndex` | `INTEGER` | | |
| `checked` | `BOOL` | | |
| `penaltyType` | `INTEGER` | | yes |
| `extra` | `TEXT` | | |

Indexes:

- `idx_NTCalendar`: (`calendarId`, `calendarType`, `checked`, `penaltyType`); non-unique.
- `sqlite_autoindex_NTCalendar_1`: (`calendarId`); unique.

### `NTChatBotCommand`

| Column | Declared type | PK | NN |
|---|---|---:|:---:|
| `channelId` | `INTEGER` | 1 | yes |
| `commandId` | `TEXT` | 2 | yes |
| `type` | `INTEGER` | | |
| `text` | `TEXT` | | |
| `commandDescription` | `TEXT` | | |
| `commandOrder` | `INTEGER` | | |
| `rating` | `INTEGER` | | |
| `lastUsedAt` | `REAL` | | |

Indexes:

- `idx_NTChatBotCommand`: (`channelId`, `commandId`, `type`, `text`); non-unique.
- `sqlite_autoindex_NTChatBotCommand_1`: (`channelId`, `commandId`); unique.

### `NTChatBotCommandContext`

| Column | Declared type | PK | NN |
|---|---|---:|:---:|
| `channelId` | `INTEGER` | 1 | yes |
| `ttl` | `REAL` | | yes |
| `updateAt` | `REAL` | | |
| `extra` | `TEXT` | | |

Indexes:

- `idx_NTChatBotCommandContext`: (`channelId`); non-unique.

### `NTChatContext`

| Column | Declared type | PK | NN |
|---|---|---:|:---:|
| `userId` | `INTEGER` | 1 | |
| `doneInitChatRoomList` | `BOOL` | | yes |
| `nextMsgId` | `INTEGER` | | yes |
| `lastTokenId` | `INTEGER` | | yes |
| `lastLossCheckLogId` | `INTEGER` | | yes |
| `lastBlindToken` | `INTEGER` | | yes |
| `notifiedLastLogId` | `INTEGER` | | yes |
| `mcmRevision` | `INTEGER` | | yes |
| `ext` | `BLOB` | | |

No separate index reported by `index_list`.

### `NTChatFolder`

| Column | Declared type | PK | NN |
|---|---|---:|:---:|
| `folderId` | `TEXT` | 1 | yes |
| `name` | `TEXT` | | |
| `chatIds` | `BLOB` | | |
| `nonChatItems` | `BLOB` | | |
| `sortOrder` | `INTEGER` | | yes |
| `type` | `INTEGER` | | yes |
| `hidden` | `BOOL` | | yes |
| `extra` | `TEXT` | | |

Indexes:

- `sqlite_autoindex_NTChatFolder_1`: (`folderId`); unique.

### `NTChatLogMeta`

| Column | Declared type | PK | NN |
|---|---|---:|:---:|
| `logId` | `INTEGER` | 1 | yes |
| `chatId` | `INTEGER` | 2 | yes |
| `linkId` | `INTEGER` | | yes |
| `type` | `INTEGER` | 3 | yes |
| `revision` | `INTEGER` | | yes |
| `content` | `TEXT` | | |
| `extra` | `TEXT` | | |
| `extraRevision` | `INTEGER` | | yes |
| `extraState` | `INTEGER` | | yes |

Indexes:

- `idx_chatLogMeta_chatid_linkid_type_extrastate`: (`chatId`, `linkId`, `type`, `extraState`); non-unique.
- `idx_chatLogMeta_logid_chatid_type`: (`logId`, `chatId`, `type`); non-unique.
- `sqlite_autoindex_NTChatLogMeta_1`: (`logId`, `chatId`, `type`); unique.

### `NTChatLogTag`

| Column | Declared type | PK | NN |
|---|---|---:|:---:|
| `logId` | `INTEGER` | 1 | yes |
| `tagId` | `INTEGER` | 2 | yes |

Indexes:

- `idx_chatLogTag_logid_tagid`: (`logId`, `tagId`); non-unique.
- `sqlite_autoindex_NTChatLogTag_1`: (`logId`, `tagId`); unique.

### `NTChatLogTagRevision`

| Column | Declared type | PK | NN |
|---|---|---:|:---:|
| `logId` | `INTEGER` | 1 | yes |
| `revision` | `INTEGER` | | yes |

Indexes:

- `idx_chatLogTagRevision_logid`: (`logId`); non-unique.

### `NTChatMessage`

| Column | Declared type | PK | NN |
|---|---|---:|:---:|
| `chatId` | `INTEGER` | 1 | yes |
| `logId` | `INTEGER` | 2 | yes |
| `prevId` | `INTEGER` | | yes |
| `msgId` | `INTEGER` | 3 | yes |
| `authorId` | `INTEGER` | | yes |
| `type` | `INTEGER` | | yes |
| `status` | `INTEGER` | | yes |
| `subType` | `INTEGER` | | yes |
| `contentFlag` | `INTEGER` | | yes |
| `attachment` | `TEXT` | | |
| `supplement` | `TEXT` | | |
| `extra` | `TEXT` | | |
| `message` | `TEXT` | | |
| `readAt` | `INTEGER` | | |
| `sentAt` | `INTEGER` | | |
| `referer` | `INTEGER` | | |
| `revision` | `INTEGER` | | yes |
| `localFilePath` | `TEXT` | | |
| `scope` | `INTEGER` | | yes |
| `threadId` | `INTEGER` | | yes |

Indexes:

- `idx_chatMessage_thread_logId`: (`chatId`, `threadId`, `logId`, `msgId`, `type`, `status`); non-unique.
- `idx_chatMessage_chatId_logId_msgId_type_status_scope`: (`chatId`, `logId`, `msgId`, `type`, `status`, `scope`); non-unique.
- `idx_chatMessage_chatId_type_subtype`: (`chatId`, `type`, `subType`); non-unique.
- `idx_chatMessage_chatId_type_contentFlag_status`: (`chatId`, `type`, `contentFlag`, `status`); non-unique.
- `idx_chatMessage_logId`: (`logId`); non-unique.
- `sqlite_autoindex_NTChatMessage_1`: (`chatId`, `logId`, `msgId`); unique.

#### `status` values

The app binary (Mac 26.10.0) embeds its `CREATE TABLE` statement, which
declares `status INTEGER NOT NULL DEFAULT -6, /* NTChatMessageStatusCreated */`.
The enum is `NTChatMessageStatus`; no other member names appear as strings in
the binary. The other meanings below come from the live experiments in
[observer-limits.md](observer-limits.md#controlled-self-chat-experiment) and
the public sources named in the last column.

| Value | Meaning | Confidence | Evidence |
|---:|---|---|---|
| -6 | Created; column default | Named | Binary SQL comment |
| -2 | Send failed | Observed once | Offline send; no automatic retry followed |
| 0 | Sending; row still has `logId = Int64.max` | Observed once | Offline send and resend |
| 1 | Sent from this Mac | Observed | Every Mac send; once changed to 4 later, cause unknown |
| 2 | Deleted for me; row and body stay | Observed | Delete-for-me; same reading in [kakaotalk-mcp-korea] |
| 3 | Received by live delivery | Working reading | Live arrival in a group room; mooo [membership trace] and [group creation trace] describe received logs processed with status 3 |
| 4 | Received by catch-up sync | Working reading | Messages fetched at app start; 3 and 4 form contiguous runs |
| 5 | System feed row (`type = 0`) | Observed | Edit and delete feeds; same reading in [kakaotalk-mcp-korea] |

Status 7 also occurs in the static snapshot (11 rows) and is unexplained.
Status 3 is not "currently unread": rows behind the room's read position and
rows authored by the account keep it. A reader should keep the raw value,
treat 0 and -2 as unconfirmed, 2 as hidden, and not derive read state from
3 or 4.

[kakaotalk-mcp-korea]: https://github.com/gayratjon-02/kakaotalk-mcp-korea/blob/5861a6adec2e5e484530b2e1df0588c9bc1ed305/src/libs/database/message-verify.ts
[membership trace]: https://github.com/frrad/mooo/blob/cffe9655b0abe364c78fab74fff68a7d1a963292/research/bridge/GROUP-MEMBERSHIP.md
[group creation trace]: https://github.com/frrad/mooo/blob/cffe9655b0abe364c78fab74fff68a7d1a963292/research/bridge/MATRIX-GROUP-CREATION.md

### `NTChatMeta`

| Column | Declared type | PK | NN |
|---|---|---:|:---:|
| `chatId` | `INTEGER` | 1 | yes |
| `type` | `INTEGER` | 2 | yes |
| `revision` | `INTEGER` | | yes |
| `authorId` | `INTEGER` | | yes |
| `content` | `TEXT` | | |
| `updatedAt` | `INTEGER` | | |
| `noticeText` | `TEXT` | | |
| `kakaoGroupId` | `INTEGER` | | yes |
| `kakaoGroupName` | `TEXT` | | |
| `kakaoGroupProfileUrl` | `TEXT` | | |
| `kakaoGroupProfileThumbnailUrl` | `TEXT` | | |
| `groupNickname` | `TEXT` | | |
| `groupProfileUrl` | `TEXT` | | |
| `groupProfileThumbnailUrl` | `TEXT` | | |

Indexes:

- `sqlite_autoindex_NTChatMeta_1`: (`chatId`, `type`); unique.

### `NTChatRoom`

| Column | Declared type | PK | NN |
|---|---|---:|:---:|
| `chatId` | `INTEGER` | 1 | yes |
| `linkId` | `INTEGER` | 2 | yes |
| `type` | `INTEGER` | | yes |
| `vtype` | `INTEGER` | | yes |
| `chatName` | `TEXT` | | |
| `fullImageUrl` | `TEXT` | | |
| `imageUrl` | `TEXT` | | |
| `metaRevisions` | `BLOB` | | |
| `favorite` | `BOOL` | | yes |
| `pushAlert` | `BOOL` | | yes |
| `hidden` | `BOOL` | | yes |
| `lastUpdatedAt` | `INTEGER` | | |
| `lastLogId` | `INTEGER` | | yes |
| `lastLogMetaRevision` | `INTEGER` | | yes |
| `lastUserLogId` | `INTEGER` | | yes |
| `lastSeenLogId` | `INTEGER` | | yes |
| `lastSyncLogId` | `INTEGER` | | yes |
| `lastSyncLogMetaRevision` | `INTEGER` | | yes |
| `lastMChatLogId` | `INTEGER` | | yes |
| `countOfNewMessage` | `INTEGER` | | yes |
| `activeMembersCount` | `INTEGER` | | yes |
| `watermarkKeys` | `BLOB` | | |
| `watermarkValues` | `BLOB` | | |
| `displayMemberIds` | `BLOB` | | |
| `directChatMemberUserId` | `INTEGER` | | yes |
| `inviterUserId` | `INTEGER` | | yes |
| `joinedAtForNewMem` | `INTEGER` | | yes |
| `token` | `INTEGER` | | yes |
| `noticeStatus` | `INTEGER` | | yes |
| `spamConfirmationStatus` | `INTEGER` | | yes |
| `extra` | `TEXT` | | |
| `pin` | `INTEGER` | | yes |

Indexes:

- `idx_chatRoom_vtype`: (`vtype`); non-unique.
- `idx_chatRoom_type`: (`type`); non-unique.
- `idx_chatRoom_pushAlert`: (`pushAlert`); non-unique.
- `idx_chatRoom_favorite`: (`favorite`); non-unique.
- `sqlite_autoindex_NTChatRoom_1`: (`chatId`, `linkId`); unique.

### `NTChatThread`

| Column | Declared type | PK | NN |
|---|---|---:|:---:|
| `chatId` | `INTEGER` | 1 | yes |
| `threadId` | `INTEGER` | 2 | yes |
| `lastLogId` | `INTEGER` | | yes |
| `lastUserLogId` | `INTEGER` | | yes |
| `lastUnreadLogId` | `INTEGER` | | yes |
| `lastReadLogId` | `INTEGER` | | yes |
| `updatedAt` | `INTEGER` | | yes |
| `count` | `INTEGER` | | yes |
| `isJoined` | `BOOL` | | yes |
| `hideNotiList` | `BOOL` | | yes |
| `checkMentionLogId` | `INTEGER` | | yes |
| `hasUnreadMention` | `BOOL` | | yes |
| `extra` | `TEXT` | | |
| `noti` | `BOOL` | | yes |

Indexes:

- `idx_thread_active`: (`hideNotiList`, `updatedAt`); non-unique.
- `sqlite_autoindex_NTChatThread_1`: (`chatId`, `threadId`); unique.

### `NTEvent`

| Column | Declared type | PK | NN |
|---|---|---:|:---:|
| `eventId` | `TEXT` | 1 | |
| `eventType` | `INTEGER` | | yes |
| `chatId` | `INTEGER` | | yes |
| `calendarId` | `TEXT` | | |
| `categoryId` | `TEXT` | | |
| `subject` | `TEXT` | | |
| `startAt` | `INTEGER` | | |
| `endAt` | `INTEGER` | | |
| `ownerInfo` | `TEXT` | | |
| `locationInfo` | `TEXT` | | |
| `color` | `TEXT` | | |
| `timeZone` | `TEXT` | | |
| `hasAttendees` | `INTEGER` | | yes |
| `isAllDay` | `INTEGER` | | yes |
| `isLunar` | `INTEGER` | | yes |
| `membersInfo` | `TEXT` | | |
| `alarmsInfo` | `TEXT` | | |
| `tagMembersInfo` | `TEXT` | | |
| `note` | `TEXT` | | |
| `memo` | `TEXT` | | |
| `attendance` | `INTEGER` | | yes |
| `recurrenceRule` | `TEXT` | | |
| `recurrenceCycle` | `INTEGER` | | yes |
| `recurrenceStartAt` | `INTEGER` | | yes |
| `recurrenceEndAt` | `INTEGER` | | |
| `updateOnly` | `INTEGER` | | yes |
| `penaltyType` | `INTEGER` | | yes |
| `extra` | `TEXT` | | |
| `revision` | `INTEGER` | | |

Indexes:

- `idx_NTEvent`: (`startAt`, `endAt`, `eventType`, `chatId`, `recurrenceEndAt`, `calendarId`, `categoryId`, `penaltyType`); non-unique.
- `sqlite_autoindex_NTEvent_1`: (`eventId`); unique.

### `NTMultiProfile`

| Column | Declared type | PK | NN |
|---|---|---:|:---:|
| `profileId` | `TEXT` | 1 | |
| `userId` | `INTEGER` | 2 | yes |
| `linkId` | `INTEGER` | 3 | yes |
| `displayName` | `TEXT` | | |
| `statusMessage` | `TEXT` | | |
| `profileImageUrl` | `TEXT` | | |
| `fullProfileImageUrl` | `TEXT` | | |
| `profileOrder` | `INTEGER` | | |
| `clientExtraInfo` | `BLOB` | | |

Indexes:

- `sqlite_autoindex_NTMultiProfile_1`: (`profileId`, `userId`, `linkId`); unique.

### `NTOpenLink`

| Column | Declared type | PK | NN |
|---|---|---:|:---:|
| `linkId` | `INTEGER` | 1 | |
| `userId` | `INTEGER` | | yes |
| `linkType` | `INTEGER` | | yes |
| `linkName` | `TEXT` | | |
| `linkUrl` | `TEXT` | | |
| `linkImageUrl` | `TEXT` | | |
| `linkIconUrl` | `TEXT` | | |
| `viewType` | `INTEGER` | | yes |
| `memberLimit` | `INTEGER` | | yes |
| `chatLimit` | `INTEGER` | | yes |
| `pushAlert` | `BOOL` | | |
| `active` | `BOOL` | | |
| `createdAt` | `INTEGER` | | |
| `linkToken` | `INTEGER` | | |
| `expired` | `BOOL` | | |
| `privilege` | `INTEGER` | | |
| `extra` | `TEXT` | | |

No separate index reported by `index_list`.

### `NTSetting`

| Column | Declared type | PK | NN |
|---|---|---:|:---:|
| `key` | `TEXT` | 1 | |
| `keyType` | `INTEGER` | | yes |
| `updatedRefAt` | `INTEGER` | | yes |
| `stringValue` | `TEXT` | | |
| `boolValue` | `BOOL` | | |
| `integerValue` | `INTEGER` | | |
| `doubleValue` | `REAL` | | |
| `dataValue` | `BLOB` | | |

Indexes:

- `sqlite_autoindex_NTSetting_1`: (`key`); unique.

### `NTTrailerTaskInfo`

| Column | Declared type | PK | NN |
|---|---|---:|:---:|
| `token` | `TEXT` | 1 | |
| `chatId` | `INTEGER` | | yes |
| `logId` | `INTEGER` | | yes |
| `msgId` | `INTEGER` | | yes |
| `insertDateSinceReferenceDate` | `REAL` | | |
| `commandInfo` | `BLOB` | | |
| `taskType` | `INTEGER` | | |

Indexes:

- `idx_trailerTaskinfo_chatId`: (`chatId`); non-unique.
- `idx_trailerTaskinfo_taskType`: (`taskType`); non-unique.
- `idx_trailerTaskinfo_token`: (`token`); non-unique.
- `sqlite_autoindex_NTTrailerTaskInfo_1`: (`token`); unique.

### `NTUser`

| Column | Declared type | PK | NN |
|---|---|---:|:---:|
| `userId` | `INTEGER` | 1 | yes |
| `linkId` | `INTEGER` | 2 | yes |
| `accountId` | `INTEGER` | | |
| `directChatId` | `INTEGER` | | yes |
| `favorite` | `BOOL` | | yes |
| `friendNickName` | `TEXT` | | |
| `friendType` | `INTEGER` | | yes |
| `fullProfileImageUrl` | `TEXT` | | |
| `hidden` | `BOOL` | | yes |
| `purged` | `BOOL` | | yes |
| `nickName` | `TEXT` | | |
| `phoneNumber` | `TEXT` | | |
| `profileImageUrl` | `TEXT` | | |
| `statusMessage` | `TEXT` | | |
| `displayName` | `TEXT` | | |
| `userType` | `INTEGER` | | yes |
| `uuid` | `TEXT` | | |
| `newlyAdded` | `BOOL` | | yes |
| `storyUrl` | `TEXT` | | |
| `profileToken` | `INTEGER` | | |
| `profileType` | `INTEGER` | | |
| `ext` | `BLOB` | | |
| `clientExtraInfo` | `BLOB` | | |
| `suspended` | `BOOL` | | yes |
| `multiProfileId` | `TEXT` | | |
| `memorial` | `BOOL` | | yes |
| `accessPermit` | `TEXT` | | |

Indexes:

- `idx_user_memorial`: (`memorial`); non-unique.
- `idx_user_suspended`: (`suspended`); non-unique.
- `idx_user_purged`: (`purged`); non-unique.
- `idx_user_userType`: (`userType`); non-unique.
- `idx_user_newlyAdded`: (`newlyAdded`); non-unique.
- `idx_user_hidden`: (`hidden`); non-unique.
- `idx_user_friendType`: (`friendType`); non-unique.
- `idx_user_favorite`: (`favorite`); non-unique.
- `sqlite_autoindex_NTUser_1`: (`userId`, `linkId`); unique.

## Public reference baselines

These are reverse-engineered descriptions, not authoritative API contracts.

- [blluv key derivation](https://gist.github.com/blluv/8418e3ef4f4aa86004657ea524f2de14).
- [kakaocli database source, 8b6ffcf](https://github.com/silver-flight-group/kakaocli/tree/8b6ffcfdaebc592a735dc1a8bd5e50037e626406/Sources/KakaoCore/Database).
- [kakaocli pending-cursor report, PR #17](https://github.com/silver-flight-group/kakaocli/pull/17)
  (proposed fix, not merged in the inspected baseline).
- [node-kakao type names/deletion bit, 8512e46](https://github.com/storycraft/node-kakao/blob/8512e4699e2cd4c26516b80d38b57b2f85a6cc8a/src/chat/chat-type.ts).
- [node-kakao attachment interfaces](https://github.com/storycraft/node-kakao/tree/8512e4699e2cd4c26516b80d38b57b2f85a6cc8a/src/chat/attachment).
- [mooo ordinary-file research, 1f1419d](https://github.com/frrad/mooo/blob/1f1419d08dd961de8b6b671302692a6ceebaf9e9/research/file.md).

## Open work

See [investigation findings and acceptance gates](db-investigation.md) for the
next evidence layer.

Message state transitions, edits/deletions, room-scoped profiles, reply content,
card/supplement semantics, and reaction/message metadata require further work.
Static observations can establish structure; controlled before/after experiments
are necessary to establish transitions. No send/edit/delete/read-state mutation
is authorized merely by this document.
