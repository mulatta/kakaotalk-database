use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::io;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::thread;
use std::time::Instant;

use plist::{Dictionary, Value};
use sha2::{Digest, Sha512};

use crate::message::UserId;

const REVISION_PREFIX: &str = "DESIGNATEDFRIENDSREVISION:";
const CHUNK: u64 = 1 << 20;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct AccountHash([u8; 64]);

impl AccountHash {
    pub fn parse(hex: &str) -> Option<Self> {
        let hex = hex.as_bytes();
        if hex.len() != 128 {
            return None;
        }
        let mut bytes = [0u8; 64];
        for (byte, [high, low]) in bytes.iter_mut().zip(hex.as_chunks().0) {
            *byte = (nibble(*high)? << 4) | nibble(*low)?;
        }
        Some(Self(bytes))
    }

    pub fn of(user: UserId) -> Self {
        Self(Sha512::digest(user.0.to_string()).into())
    }

    pub fn matches(&self, user: UserId) -> bool {
        *self == Self::of(user)
    }
}

impl fmt::Debug for AccountHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AccountHash(")?;
        for byte in self.0 {
            write!(f, "{byte:02x}")?;
        }
        f.write_str(")")
    }
}

fn nibble(digit: u8) -> Option<u8> {
    char::from(digit).to_digit(16).map(|value| value as u8)
}

pub fn preference_files(home: &Path) -> Vec<PathBuf> {
    let container = home.join("Library/Containers/com.kakao.KakaoTalkMac/Data/Library/Preferences");
    let mut files: Vec<PathBuf> = fs::read_dir(container)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(OsStr::to_str)
                .is_some_and(|name| {
                    name.starts_with("com.kakao.KakaoTalkMac") && name.ends_with(".plist")
                })
        })
        .collect();
    files.sort();
    let global = home.join("Library/Preferences/com.kakao.KakaoTalkMac.plist");
    if global.exists() {
        files.push(global);
    }
    files
}

pub fn active_hashes(files: &[PathBuf]) -> io::Result<Vec<AccountHash>> {
    let unset = AccountHash::of(UserId(0));
    let mut hashes = Vec::new();
    for path in files {
        for (key, value) in read_dictionary(path)? {
            let Some(hash) = key
                .strip_prefix(REVISION_PREFIX)
                .and_then(AccountHash::parse)
            else {
                continue;
            };
            if hash != unset && is_nonzero(&value) && !hashes.contains(&hash) {
                hashes.push(hash);
            }
        }
    }
    Ok(hashes)
}

fn read_dictionary(path: &Path) -> io::Result<Dictionary> {
    let failed = |kind, reason: &dyn fmt::Display| {
        io::Error::new(kind, format!("{}: {reason}", path.display()))
    };
    let bytes = fs::read(path).map_err(|error| failed(error.kind(), &error))?;
    Value::from_reader(io::Cursor::new(bytes))
        .map_err(|error| failed(io::ErrorKind::InvalidData, &error))?
        .into_dictionary()
        .ok_or_else(|| failed(io::ErrorKind::InvalidData, &"root is not a dictionary"))
}

fn is_nonzero(value: &Value) -> bool {
    match value {
        Value::Integer(number) => number.as_signed() != Some(0),
        Value::Real(number) => *number != 0.0,
        _ => false,
    }
}

pub fn recover(hashes: &[AccountHash], deadline: Instant) -> Vec<(AccountHash, UserId)> {
    let found: Vec<OnceLock<UserId>> = hashes.iter().map(|_| OnceLock::new()).collect();
    let missing = AtomicUsize::new(hashes.len());
    let next = AtomicU64::new(0);
    let threads = thread::available_parallelism().map_or(1, NonZeroUsize::get);
    thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let mut buffer = [0u8; 20];
                while missing.load(Ordering::Relaxed) > 0 && Instant::now() < deadline {
                    let start = next.fetch_add(CHUNK, Ordering::Relaxed);
                    let end = start + CHUNK;
                    if i64::try_from(end).is_err() {
                        return;
                    }
                    for candidate in start..end {
                        let digest = Sha512::digest(decimal(candidate, &mut buffer));
                        for (wanted, slot) in hashes.iter().zip(&found) {
                            if digest.as_slice() == wanted.0
                                && slot.set(UserId(candidate as i64)).is_ok()
                            {
                                missing.fetch_sub(1, Ordering::Relaxed);
                            }
                        }
                    }
                }
            });
        }
    });
    hashes
        .iter()
        .zip(found)
        .filter_map(|(hash, slot)| slot.into_inner().map(|user| (*hash, user)))
        .collect()
}

fn decimal(mut number: u64, buffer: &mut [u8; 20]) -> &[u8] {
    let mut start = buffer.len();
    loop {
        start -= 1;
        buffer[start] = b'0' + (number % 10) as u8;
        number /= 10;
        if number == 0 {
            return &buffer[start..];
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tempfile::TempDir;

    use super::*;

    const HASH_12345: &str = "3627909a29c31381a071ec27f7c9ca97726182aed29a7ddd2e54353322cfb30abb9e3a6df2ac2c20fe23436311d678564d0c8d305930575f60e2d3d048184d79";
    const HASH_3000017: &str = "db6b4fc102353dcbb58055c6b84521daa7f6a66bf5d8095b27f70f705c29fbe15eafcce99985af9f48933d68de851370c8b45cfa34da0505ce77fd8263cb5b37";
    const HASH_ZERO: &str = "31bca02094eb78126a517b206a88c73cfa9ec6f704c7030d18212cace820f025f00bf0ea68dbf3f3a5436ca63b53bf7bf80ad8d5de7d8359d0b7fed9dbc3ab99";
    const HASH_WORD: &str = "1120073317f32dc4fa805e721c2b760fc379bdb7ea3b8d1943402d1f51b183a2ac3ef86cdaede190dd36c95b578b1b2ff5dd9ebeff41eb3e11846d6a389fe5f5";

    fn hash(hex: &str) -> AccountHash {
        AccountHash::parse(hex).unwrap()
    }

    #[test]
    fn parse_ignores_case() {
        assert_eq!(
            AccountHash::parse(&HASH_12345.to_uppercase()),
            AccountHash::parse(HASH_12345)
        );
        assert!(AccountHash::parse(HASH_12345).is_some());
    }

    #[test]
    fn parse_rejects_wrong_length_and_non_hex() {
        let non_ascii = format!("{}é", &HASH_12345[..126]);
        let non_hex = format!("{}g", &HASH_12345[..127]);
        for text in [
            "",
            &HASH_12345[..127],
            &format!("{HASH_12345}0"),
            &non_hex,
            &non_ascii,
        ] {
            assert_eq!(AccountHash::parse(text), None, "{text}");
        }
    }

    #[test]
    fn of_is_sha512_of_decimal_id() {
        assert_eq!(AccountHash::of(UserId(12345)), hash(HASH_12345));
        assert_eq!(AccountHash::of(UserId(3000017)), hash(HASH_3000017));
    }

    #[test]
    fn matches_only_its_own_id() {
        let hash = hash(HASH_12345);
        assert!(hash.matches(UserId(12345)));
        assert!(!hash.matches(UserId(12346)));
        assert!(!hash.matches(UserId(3000017)));
    }

    #[test]
    fn debug_shows_hex() {
        assert!(format!("{:?}", hash(HASH_12345)).contains(HASH_12345));
    }

    fn write_plist(path: &Path, entries: &[(&str, Value)]) {
        let dictionary: Dictionary = entries
            .iter()
            .map(|(key, value)| ((*key).to_owned(), value.clone()))
            .collect();
        Value::Dictionary(dictionary).to_file_binary(path).unwrap();
    }

    fn revision(hex: &str) -> String {
        format!("DESIGNATEDFRIENDSREVISION:{hex}")
    }

    #[test]
    fn active_hashes_keeps_nonzero_revisions_once_in_order() {
        let dir = TempDir::new().unwrap();
        let first = dir.path().join("first.plist");
        let second = dir.path().join("second.plist");
        write_plist(
            &first,
            &[
                ("UnrelatedKey", Value::Integer(7.into())),
                (&revision(HASH_3000017), Value::Integer(0.into())),
                (&revision(HASH_ZERO), Value::Integer(5.into())),
                (&revision(&"z".repeat(128)), Value::Integer(5.into())),
                (&revision(HASH_12345), Value::Integer(42.into())),
                (&revision(HASH_WORD), Value::String("1".to_owned())),
            ],
        );
        write_plist(
            &second,
            &[
                (&revision(&HASH_12345.to_uppercase()), Value::Real(1.5)),
                (&revision(HASH_3000017), Value::Real(2.0)),
            ],
        );
        assert_eq!(
            active_hashes(&[first, second]).unwrap(),
            vec![hash(HASH_12345), hash(HASH_3000017)]
        );
    }

    #[test]
    fn active_hashes_rejects_corrupt_file() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("corrupt.plist");
        fs::write(&path, b"bplist00\xff\xff not a plist").unwrap();
        let error = active_hashes(&[path]).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn active_hashes_rejects_non_dictionary_root() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("array.plist");
        Value::Array(vec![Value::Integer(1.into())])
            .to_file_binary(&path)
            .unwrap();
        let error = active_hashes(&[path]).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn active_hashes_reports_missing_file() {
        let dir = TempDir::new().unwrap();
        let error = active_hashes(&[dir.path().join("missing.plist")]).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn recover_finds_each_id_in_input_order() {
        let wanted = [hash(HASH_3000017), hash(HASH_12345)];
        let deadline = Instant::now() + Duration::from_secs(120);
        assert_eq!(
            recover(&wanted, deadline),
            vec![
                (hash(HASH_3000017), UserId(3000017)),
                (hash(HASH_12345), UserId(12345)),
            ]
        );
    }

    #[test]
    fn recover_stops_at_deadline() {
        let start = Instant::now();
        let found = recover(&[hash(HASH_WORD)], start + Duration::from_millis(300));
        assert_eq!(found, vec![]);
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "{:?}",
            start.elapsed()
        );
    }

    #[test]
    fn recover_of_nothing_returns_at_once() {
        let start = Instant::now();
        assert_eq!(recover(&[], start + Duration::from_secs(3600)), vec![]);
        assert!(start.elapsed() < Duration::from_secs(1));
    }

    fn touch(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"").unwrap();
    }

    #[test]
    fn preference_files_lists_container_plists_then_global() {
        let home = TempDir::new().unwrap();
        let container = home
            .path()
            .join("Library/Containers/com.kakao.KakaoTalkMac/Data/Library/Preferences");
        let global = home
            .path()
            .join("Library/Preferences/com.kakao.KakaoTalkMac.plist");
        for name in [
            "com.kakao.KakaoTalkMac.plist",
            "com.kakao.KakaoTalkMac.Extra.plist",
            "com.kakao.KakaoTalkMac.Extra.txt",
            "com.apple.Other.plist",
        ] {
            touch(&container.join(name));
        }
        touch(&global);
        assert_eq!(
            preference_files(home.path()),
            vec![
                container.join("com.kakao.KakaoTalkMac.Extra.plist"),
                container.join("com.kakao.KakaoTalkMac.plist"),
                global,
            ]
        );
    }

    #[test]
    fn preference_files_of_empty_home_is_empty() {
        let home = TempDir::new().unwrap();
        assert_eq!(preference_files(home.path()), Vec::<PathBuf>::new());
    }
}
