#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChatId(pub i64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LogId(pub i64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MsgId(pub i64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UserId(pub i64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Position {
    Log(LogId),
    Pending,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StorageKey {
    pub chat: ChatId,
    pub position: Position,
    pub msg: MsgId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawMessage {
    pub chat_id: i64,
    pub log_id: i64,
    pub prev_id: i64,
    pub msg_id: i64,
    pub author_id: i64,
    pub r#type: i64,
    pub status: i64,
    pub sub_type: i64,
    pub content_flag: i64,
    pub attachment: Option<String>,
    pub supplement: Option<String>,
    pub extra: Option<String>,
    pub message: Option<String>,
    pub read_at: Option<i64>,
    pub sent_at: Option<i64>,
    pub referer: Option<i64>,
    pub revision: i64,
    pub local_file_path: Option<String>,
    pub scope: i64,
    pub thread_id: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SendState {
    Sending,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HiddenReason {
    DeletedForEveryone,
    DeletedForMe,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Feed {
    Edit { target: LogId, revision: i64 },
    Delete { target: LogId, by_host: bool },
    Other { feed_type: i64 },
    Malformed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    Unconfirmed {
        chat: ChatId,
        msg: MsgId,
        state: SendState,
    },
    Hidden {
        key: StorageKey,
        reason: HiddenReason,
    },
    Feed {
        key: StorageKey,
        author: UserId,
        feed: Feed,
    },
    HistoryGap {
        key: StorageKey,
    },
    Message {
        key: StorageKey,
        author: UserId,
        kind: i64,
        status: i64,
        revision: i64,
        sent_at: Option<i64>,
        text: Option<String>,
        attachment: Option<String>,
    },
}

const PENDING_LOG: i64 = i64::MAX;
const DELETED_BIT: i64 = 0x4000;
const FEED_TYPE: i64 = 0;
const HISTORY_GAP_TYPE: i64 = 1999;

impl From<RawMessage> for Entry {
    fn from(raw: RawMessage) -> Self {
        let chat = ChatId(raw.chat_id);
        let msg = MsgId(raw.msg_id);
        let position = match raw.log_id {
            PENDING_LOG => Position::Pending,
            log => Position::Log(LogId(log)),
        };
        if position == Position::Pending || matches!(raw.status, 0 | -2) {
            let state = match raw.status {
                -2 => SendState::Failed,
                _ => SendState::Sending,
            };
            return Entry::Unconfirmed { chat, msg, state };
        }
        let key = StorageKey {
            chat,
            position,
            msg,
        };
        if raw.r#type & DELETED_BIT != 0 {
            return Entry::Hidden {
                key,
                reason: HiddenReason::DeletedForEveryone,
            };
        }
        if raw.status == 2 {
            return Entry::Hidden {
                key,
                reason: HiddenReason::DeletedForMe,
            };
        }
        let author = UserId(raw.author_id);
        match raw.r#type {
            FEED_TYPE => Entry::Feed {
                key,
                author,
                feed: raw
                    .message
                    .as_deref()
                    .and_then(parse_feed)
                    .unwrap_or(Feed::Malformed),
            },
            HISTORY_GAP_TYPE => Entry::HistoryGap { key },
            kind => Entry::Message {
                key,
                author,
                kind,
                status: raw.status,
                revision: raw.revision,
                sent_at: raw.sent_at,
                text: raw.message,
                attachment: raw.attachment,
            },
        }
    }
}

fn parse_feed(json: &str) -> Option<Feed> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let int = |field: &str| value.get(field)?.as_i64();
    let target = || int("logId").map(LogId);
    Some(match int("feedType")? {
        25 => Feed::Edit {
            target: target()?,
            revision: int("targetRevision")?,
        },
        14 => Feed::Delete {
            target: target()?,
            by_host: match value.get("byHost") {
                None => false,
                Some(by_host) => by_host.as_bool()?,
            },
        },
        feed_type => Feed::Other { feed_type },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHAT: i64 = 100;
    const LOG: i64 = 200;
    const MSG: i64 = 300;
    const AUTHOR: i64 = 400;
    const DELETED: i64 = 0x4000;

    fn row(r#type: i64, status: i64) -> RawMessage {
        RawMessage {
            chat_id: CHAT,
            log_id: LOG,
            prev_id: 0,
            msg_id: MSG,
            author_id: AUTHOR,
            r#type,
            status,
            sub_type: 0,
            content_flag: 0,
            attachment: None,
            supplement: None,
            extra: None,
            message: None,
            read_at: None,
            sent_at: None,
            referer: None,
            revision: 0,
            local_file_path: None,
            scope: 0,
            thread_id: 0,
        }
    }

    fn feed_row(json: &str) -> RawMessage {
        RawMessage {
            message: Some(json.to_owned()),
            msg_id: 0,
            ..row(0, 5)
        }
    }

    fn key() -> StorageKey {
        StorageKey {
            chat: ChatId(CHAT),
            position: Position::Log(LogId(LOG)),
            msg: MsgId(MSG),
        }
    }

    fn feed_key() -> StorageKey {
        StorageKey {
            msg: MsgId(0),
            ..key()
        }
    }

    #[test]
    fn text_row_is_a_message() {
        let raw = RawMessage {
            message: Some("hello".to_owned()),
            attachment: Some("{}".to_owned()),
            extra: Some("{\"modifyHistory\":{}}".to_owned()),
            supplement: Some("{}".to_owned()),
            sent_at: Some(1_700_000_000),
            revision: 1,
            ..row(1, 1)
        };
        assert_eq!(
            Entry::from(raw),
            Entry::Message {
                key: key(),
                author: UserId(AUTHOR),
                kind: 1,
                status: 1,
                revision: 1,
                sent_at: Some(1_700_000_000),
                text: Some("hello".to_owned()),
                attachment: Some("{}".to_owned()),
            }
        );
    }

    #[test]
    fn pending_sentinel_row_is_sending() {
        let raw = RawMessage {
            log_id: i64::MAX,
            message: Some("hello".to_owned()),
            ..row(1, 0)
        };
        assert_eq!(
            Entry::from(raw),
            Entry::Unconfirmed {
                chat: ChatId(CHAT),
                msg: MsgId(MSG),
                state: SendState::Sending,
            }
        );
    }

    #[test]
    fn pending_sentinel_row_with_other_status_is_sending() {
        let raw = RawMessage {
            log_id: i64::MAX,
            ..row(1, 1)
        };
        assert_eq!(
            Entry::from(raw),
            Entry::Unconfirmed {
                chat: ChatId(CHAT),
                msg: MsgId(MSG),
                state: SendState::Sending,
            }
        );
    }

    #[test]
    fn status_minus_two_is_failed() {
        let raw = RawMessage {
            log_id: i64::MAX,
            ..row(1, -2)
        };
        assert_eq!(
            Entry::from(raw),
            Entry::Unconfirmed {
                chat: ChatId(CHAT),
                msg: MsgId(MSG),
                state: SendState::Failed,
            }
        );
    }

    #[test]
    fn status_zero_with_real_log_is_sending() {
        assert_eq!(
            Entry::from(row(1, 0)),
            Entry::Unconfirmed {
                chat: ChatId(CHAT),
                msg: MsgId(MSG),
                state: SendState::Sending,
            }
        );
    }

    #[test]
    fn deletion_bit_hides_received_row_and_its_content() {
        let raw = RawMessage {
            message: Some("secret".to_owned()),
            attachment: Some("{\"k\":\"v\"}".to_owned()),
            extra: Some("{\"byHost\":false}".to_owned()),
            ..row(1 | DELETED, 3)
        };
        assert_eq!(
            Entry::from(raw),
            Entry::Hidden {
                key: key(),
                reason: HiddenReason::DeletedForEveryone,
            }
        );
    }

    #[test]
    fn deletion_bit_wins_over_status_two() {
        assert_eq!(
            Entry::from(row(1 | DELETED, 2)),
            Entry::Hidden {
                key: key(),
                reason: HiddenReason::DeletedForEveryone,
            }
        );
    }

    #[test]
    fn status_two_is_deleted_for_me() {
        let raw = RawMessage {
            message: Some("secret".to_owned()),
            ..row(1, 2)
        };
        assert_eq!(
            Entry::from(raw),
            Entry::Hidden {
                key: key(),
                reason: HiddenReason::DeletedForMe,
            }
        );
    }

    #[test]
    fn remote_edit_of_deleted_for_me_row_stays_hidden() {
        let raw = RawMessage {
            message: Some("edited".to_owned()),
            extra: Some("{\"modifyHistory\":{\"initMessage\":\"secret\"}}".to_owned()),
            revision: 3,
            ..row(1, 2)
        };
        assert_eq!(
            Entry::from(raw),
            Entry::Hidden {
                key: key(),
                reason: HiddenReason::DeletedForMe,
            }
        );
    }

    #[test]
    fn feed_25_is_an_edit() {
        assert_eq!(
            Entry::from(feed_row(
                r#"{"feedType":25,"logId":150,"targetRevision":2,"hidden":true}"#
            )),
            Entry::Feed {
                key: feed_key(),
                author: UserId(AUTHOR),
                feed: Feed::Edit {
                    target: LogId(150),
                    revision: 2,
                },
            }
        );
    }

    #[test]
    fn feed_14_is_a_delete_by_host() {
        assert_eq!(
            Entry::from(feed_row(
                r#"{"feedType":14,"logId":150,"hidden":true,"byHost":true}"#
            )),
            Entry::Feed {
                key: feed_key(),
                author: UserId(AUTHOR),
                feed: Feed::Delete {
                    target: LogId(150),
                    by_host: true,
                },
            }
        );
    }

    #[test]
    fn feed_14_without_by_host_is_not_by_host() {
        assert_eq!(
            Entry::from(feed_row(r#"{"feedType":14,"logId":150}"#)),
            Entry::Feed {
                key: feed_key(),
                author: UserId(AUTHOR),
                feed: Feed::Delete {
                    target: LogId(150),
                    by_host: false,
                },
            }
        );
    }

    #[test]
    fn unknown_feed_type_is_kept() {
        assert_eq!(
            Entry::from(feed_row(r#"{"feedType":4,"members":[]}"#)),
            Entry::Feed {
                key: feed_key(),
                author: UserId(AUTHOR),
                feed: Feed::Other { feed_type: 4 },
            }
        );
    }

    #[test]
    fn unreadable_feed_is_malformed() {
        let malformed = Entry::Feed {
            key: feed_key(),
            author: UserId(AUTHOR),
            feed: Feed::Malformed,
        };
        for json in [
            "not json",
            "[]",
            r#"{"logId":150}"#,
            r#"{"feedType":"25","logId":150,"targetRevision":2}"#,
            r#"{"feedType":25,"logId":150}"#,
            r#"{"feedType":25,"logId":1.5,"targetRevision":2}"#,
            r#"{"feedType":14}"#,
            r#"{"feedType":14,"logId":150,"byHost":"yes"}"#,
        ] {
            assert_eq!(Entry::from(feed_row(json)), malformed, "{json}");
        }
        assert_eq!(
            Entry::from(row(0, 5)),
            Entry::Feed {
                key: key(),
                author: UserId(AUTHOR),
                feed: Feed::Malformed,
            }
        );
    }

    #[test]
    fn feed_target_above_f64_precision_is_exact() {
        let target = (1_i64 << 53) + 1;
        assert_eq!(
            Entry::from(feed_row(&format!(
                r#"{{"feedType":25,"logId":{target},"targetRevision":1}}"#
            ))),
            Entry::Feed {
                key: feed_key(),
                author: UserId(AUTHOR),
                feed: Feed::Edit {
                    target: LogId(target),
                    revision: 1,
                },
            }
        );
    }

    #[test]
    fn type_1999_is_a_history_gap() {
        let raw = RawMessage {
            msg_id: i64::MAX,
            author_id: 0,
            ..row(1999, 1)
        };
        assert_eq!(
            Entry::from(raw),
            Entry::HistoryGap {
                key: StorageKey {
                    msg: MsgId(i64::MAX),
                    ..key()
                },
            }
        );
    }

    #[test]
    fn undocumented_status_stays_a_message() {
        for status in [7, -6] {
            let raw = RawMessage {
                message: Some("hello".to_owned()),
                ..row(1, status)
            };
            assert_eq!(
                Entry::from(raw),
                Entry::Message {
                    key: key(),
                    author: UserId(AUTHOR),
                    kind: 1,
                    status,
                    revision: 0,
                    sent_at: None,
                    text: Some("hello".to_owned()),
                    attachment: None,
                }
            );
        }
    }
}
