use std::fmt;
use std::path::Path;

use rusqlite::{Connection, ErrorCode, OpenFlags, OptionalExtension, params};

use crate::key::Key;
use crate::message::{ChatId, LogId, RawMessage, UserId};

#[derive(Debug)]
pub struct Database {
    connection: Connection,
}

#[derive(Debug)]
pub enum OpenError {
    NotSqlCipher,
    WrongKey,
    WrongAccount { found: UserId },
    Sqlite(rusqlite::Error),
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OpenError::NotSqlCipher => f.write_str("linked SQLite is not SQLCipher"),
            OpenError::WrongKey => f.write_str("key does not decrypt the database"),
            OpenError::WrongAccount { found } => {
                write!(f, "database belongs to account {}", found.0)
            }
            OpenError::Sqlite(error) => write!(f, "sqlite: {error}"),
        }
    }
}

impl std::error::Error for OpenError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            OpenError::Sqlite(error) => Some(error),
            _ => None,
        }
    }
}

impl Database {
    pub fn open(path: &Path, key: &Key, expected: UserId) -> Result<Database, OpenError> {
        let connection = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(OpenError::Sqlite)?;
        connection
            .key(None::<&str>, key.0.as_bytes(), false)
            .map_err(OpenError::Sqlite)?;
        connection
            .pragma_update(None, "cipher_compatibility", 3)
            .map_err(OpenError::Sqlite)?;
        connection
            .pragma_update(None, "query_only", true)
            .map_err(OpenError::Sqlite)?;
        let version: Option<String> = connection
            .query_row("PRAGMA cipher_version", [], |row| row.get(0))
            .optional()
            .map_err(OpenError::Sqlite)?;
        if version.is_none_or(|version| version.is_empty()) {
            return Err(OpenError::NotSqlCipher);
        }
        let found = connection
            .query_row("SELECT userId FROM NTChatContext LIMIT 1", [], |row| {
                row.get(0).map(UserId)
            })
            .map_err(|error| match error.sqlite_error_code() {
                Some(ErrorCode::NotADatabase) => OpenError::WrongKey,
                _ => OpenError::Sqlite(error),
            })?;
        if found != expected {
            return Err(OpenError::WrongAccount { found });
        }
        Ok(Database { connection })
    }

    pub fn messages_after(
        &self,
        chat: ChatId,
        after: LogId,
        limit: u32,
    ) -> rusqlite::Result<Vec<RawMessage>> {
        let mut statement = self.connection.prepare_cached(
            "SELECT chatId, logId, prevId, msgId, authorId, type, status, subType,
                    contentFlag, attachment, supplement, extra, message,
                    CAST(readAt AS INTEGER), CAST(sentAt AS INTEGER), referer, revision,
                    localFilePath, scope, threadId
             FROM NTChatMessage
             WHERE chatId = ?1 AND logId > ?2
             ORDER BY logId, msgId
             LIMIT ?3",
        )?;
        let rows = statement.query_map(params![chat.0, after.0, limit], |row| {
            Ok(RawMessage {
                chat_id: row.get(0)?,
                log_id: row.get(1)?,
                prev_id: row.get(2)?,
                msg_id: row.get(3)?,
                author_id: row.get(4)?,
                r#type: row.get(5)?,
                status: row.get(6)?,
                sub_type: row.get(7)?,
                content_flag: row.get(8)?,
                attachment: row.get(9)?,
                supplement: row.get(10)?,
                extra: row.get(11)?,
                message: row.get(12)?,
                read_at: row.get(13)?,
                sent_at: row.get(14)?,
                referer: row.get(15)?,
                revision: row.get(16)?,
                local_file_path: row.get(17)?,
                scope: row.get(18)?,
                thread_id: row.get(19)?,
            })
        })?;
        rows.collect()
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::LazyLock;

    use tempfile::TempDir;

    use super::*;
    use crate::key::{PlatformUuid, derive};
    use crate::message::{ChatId, Entry, MsgId, SendState};

    const OWNER: UserId = UserId(1001);
    const CHAT: i64 = 77;
    const OTHER_CHAT: i64 = 78;
    const PENDING: i64 = i64::MAX;

    static KEY: LazyLock<Key> = LazyLock::new(|| {
        let uuid = PlatformUuid::new("00000000-1111-2222-3333-444444444444").unwrap();
        derive(OWNER, &uuid).1
    });
    static OTHER_KEY: LazyLock<Key> = LazyLock::new(|| {
        let uuid = PlatformUuid::new("55555555-6666-7777-8888-999999999999").unwrap();
        derive(OWNER, &uuid).1
    });

    struct Fixture {
        _dir: TempDir,
        path: PathBuf,
        connection: Connection,
    }

    fn encrypted(owner: UserId) -> Fixture {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("synthetic.db");
        let connection = Connection::open(&path).unwrap();
        connection.pragma_update(None, "key", &KEY.0).unwrap();
        connection
            .pragma_update(None, "cipher_compatibility", 3)
            .unwrap();
        create_tables(&connection, owner);
        Fixture {
            _dir: dir,
            path,
            connection,
        }
    }

    fn create_tables(connection: &Connection, owner: UserId) {
        connection
            .execute_batch(
                "CREATE TABLE NTChatContext (userId INTEGER PRIMARY KEY);
                 CREATE TABLE NTChatMessage (
                     chatId INTEGER NOT NULL,
                     logId INTEGER NOT NULL,
                     prevId INTEGER NOT NULL,
                     msgId INTEGER NOT NULL,
                     authorId INTEGER NOT NULL,
                     type INTEGER NOT NULL,
                     status INTEGER NOT NULL,
                     subType INTEGER NOT NULL,
                     contentFlag INTEGER NOT NULL,
                     attachment TEXT,
                     supplement TEXT,
                     extra TEXT,
                     message TEXT,
                     readAt INTEGER,
                     sentAt INTEGER,
                     referer INTEGER,
                     revision INTEGER NOT NULL,
                     localFilePath TEXT,
                     scope INTEGER NOT NULL,
                     threadId INTEGER NOT NULL,
                     PRIMARY KEY (chatId, logId, msgId)
                 );",
            )
            .unwrap();
        connection
            .execute("INSERT INTO NTChatContext (userId) VALUES (?1)", [owner.0])
            .unwrap();
    }

    fn row(chat_id: i64, log_id: i64, msg_id: i64) -> RawMessage {
        RawMessage {
            chat_id,
            log_id,
            prev_id: log_id - 1,
            msg_id,
            author_id: 2002,
            r#type: 1,
            status: 1,
            sub_type: 3,
            content_flag: 4,
            attachment: Some(format!("{{\"a\":{log_id}}}")),
            supplement: Some("{\"s\":1}".to_owned()),
            extra: None,
            message: Some(format!("text {log_id}/{msg_id}")),
            read_at: Some(1_700_000_100 + msg_id),
            sent_at: Some(1_700_000_000 + msg_id),
            referer: None,
            revision: 2,
            local_file_path: Some("/synthetic/path".to_owned()),
            scope: 1,
            thread_id: 0,
        }
    }

    fn insert(connection: &Connection, raw: &RawMessage) {
        connection
            .execute(
                "INSERT INTO NTChatMessage VALUES
                 (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10,
                  ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)",
                params![
                    raw.chat_id,
                    raw.log_id,
                    raw.prev_id,
                    raw.msg_id,
                    raw.author_id,
                    raw.r#type,
                    raw.status,
                    raw.sub_type,
                    raw.content_flag,
                    raw.attachment,
                    raw.supplement,
                    raw.extra,
                    raw.message,
                    raw.read_at,
                    raw.sent_at,
                    raw.referer,
                    raw.revision,
                    raw.local_file_path,
                    raw.scope,
                    raw.thread_id,
                ],
            )
            .unwrap();
    }

    #[test]
    fn reads_chat_rows_after_cursor_in_order_up_to_limit() {
        let fixture = encrypted(OWNER);
        for raw in [
            row(CHAT, 30, 1),
            row(CHAT, 10, 1),
            row(CHAT, 20, 2),
            row(OTHER_CHAT, 25, 1),
            row(CHAT, 20, 1),
            row(CHAT, 40, 1),
        ] {
            insert(&fixture.connection, &raw);
        }
        let database = Database::open(&fixture.path, &KEY, OWNER).unwrap();
        assert_eq!(
            database.messages_after(ChatId(CHAT), LogId(10), 3).unwrap(),
            vec![row(CHAT, 20, 1), row(CHAT, 20, 2), row(CHAT, 30, 1)]
        );
        assert_eq!(
            database
                .messages_after(ChatId(CHAT), LogId(30), 10)
                .unwrap(),
            vec![row(CHAT, 40, 1)]
        );
    }

    #[test]
    fn fractional_timestamps_read_as_integer_part() {
        let fixture = encrypted(OWNER);
        insert(&fixture.connection, &row(CHAT, 20, 1));
        fixture
            .connection
            .execute(
                "UPDATE NTChatMessage SET sentAt = 1700000123.75, readAt = 1700000456.5",
                [],
            )
            .unwrap();
        let database = Database::open(&fixture.path, &KEY, OWNER).unwrap();
        let rows = database.messages_after(ChatId(CHAT), LogId(0), 10).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].sent_at, Some(1_700_000_123));
        assert_eq!(rows[0].read_at, Some(1_700_000_456));
    }

    #[test]
    fn pending_row_is_returned_and_unconfirmed() {
        let fixture = encrypted(OWNER);
        insert(&fixture.connection, &row(CHAT, 20, 1));
        insert(
            &fixture.connection,
            &RawMessage {
                status: 0,
                ..row(CHAT, PENDING, 9)
            },
        );
        let database = Database::open(&fixture.path, &KEY, OWNER).unwrap();
        let rows = database
            .messages_after(ChatId(CHAT), LogId(20), 10)
            .unwrap();
        assert_eq!(
            rows.into_iter().map(Entry::from).collect::<Vec<_>>(),
            vec![Entry::Unconfirmed {
                chat: ChatId(CHAT),
                msg: MsgId(9),
                state: SendState::Sending,
            }]
        );
    }

    #[test]
    fn wrong_key_is_wrong_key() {
        let fixture = encrypted(OWNER);
        assert!(matches!(
            Database::open(&fixture.path, &OTHER_KEY, OWNER),
            Err(OpenError::WrongKey)
        ));
    }

    #[test]
    fn other_account_is_wrong_account() {
        let fixture = encrypted(UserId(3003));
        assert!(matches!(
            Database::open(&fixture.path, &KEY, OWNER),
            Err(OpenError::WrongAccount {
                found: UserId(3003)
            })
        ));
    }

    #[test]
    fn plain_sqlite_file_is_wrong_key() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("plain.db");
        create_tables(&Connection::open(&path).unwrap(), OWNER);
        assert!(matches!(
            Database::open(&path, &KEY, OWNER),
            Err(OpenError::WrongKey)
        ));
    }

    #[test]
    fn key_never_appears_in_output() {
        let fixture = encrypted(UserId(3003));
        let secret = KEY.0.as_str();
        assert!(!format!("{:?}", *KEY).contains(secret));
        let errors = [
            Database::open(&fixture.path, &KEY, OWNER).unwrap_err(),
            Database::open(&fixture.path, &OTHER_KEY, OWNER).unwrap_err(),
            Database::open(&fixture._dir.path().join("missing.db"), &KEY, OWNER).unwrap_err(),
            OpenError::NotSqlCipher,
        ];
        for error in errors {
            assert!(!format!("{error}").contains(secret), "{error}");
            assert!(!format!("{error:?}").contains(secret), "{error:?}");
        }
    }
}
