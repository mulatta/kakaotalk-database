use std::fmt;
use std::io;
use std::process::Command;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use sha1::{Digest, Sha1};
use sha2::Sha256;

use crate::message::UserId;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatformUuid(String);

impl PlatformUuid {
    pub fn new(uuid: &str) -> Option<Self> {
        let valid = uuid.len() == 36 && uuid.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
        valid.then(|| Self(uuid.to_owned()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatabaseName(pub String);

#[derive(Clone)]
pub struct Key(pub(crate) String);

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Key(<redacted>)")
    }
}

pub fn platform_uuid() -> io::Result<PlatformUuid> {
    let output = Command::new("/usr/sbin/ioreg")
        .args(["-rd1", "-c", "IOPlatformExpertDevice"])
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!("ioreg failed: {}", output.status)));
    }
    parse_ioreg(&String::from_utf8_lossy(&output.stdout)).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "ioreg output has no IOPlatformUUID",
        )
    })
}

fn parse_ioreg(output: &str) -> Option<PlatformUuid> {
    output.lines().find_map(|line| {
        let value = line
            .trim()
            .strip_prefix("\"IOPlatformUUID\"")?
            .trim_start()
            .strip_prefix('=')?
            .trim_start()
            .strip_prefix('"')?
            .strip_suffix('"')?;
        PlatformUuid::new(value)
    })
}

pub fn derive(user: UserId, uuid: &PlatformUuid) -> (DatabaseName, Key) {
    let uuid = uuid.0.as_str();
    let user = user.0.to_string();
    let digest = [
        Sha1::digest(uuid).as_slice(),
        Sha256::digest(uuid).as_slice(),
    ]
    .concat();
    let hashed = STANDARD.encode(digest);
    let name_material = [".", "F", &user, "A", "F", &reversed(uuid), ".", "|"].join(".");
    let name = pbkdf2(&name_material, &reversed(&hashed))[28..106].to_owned();
    let key_material = [
        "A",
        &hashed,
        "|",
        "F",
        &uuid[..5],
        "H",
        &user,
        "|",
        &uuid[7..],
    ]
    .join("F");
    let key = pbkdf2(&reversed(&key_material), &uuid[uuid.len() * 3 / 10..]);
    (DatabaseName(name), Key(key))
}

fn reversed(text: &str) -> String {
    text.chars().rev().collect()
}

fn pbkdf2(password: &str, salt: &str) -> String {
    let mut out = [0u8; 128];
    pbkdf2::pbkdf2_hmac::<Sha256>(password.as_bytes(), salt.as_bytes(), 100_000, &mut out);
    out.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(user: i64, uuid: &str, name: &str, key: &str) {
        let uuid = PlatformUuid::new(uuid).unwrap();
        let (got_name, got_key) = derive(UserId(user), &uuid);
        assert_eq!(got_name, DatabaseName(name.to_owned()));
        assert_eq!(got_key.0, key);
    }

    #[test]
    fn derives_first_vector() {
        check(
            123456789,
            "01234567-89AB-CDEF-0123-456789ABCDEF",
            "6c41eb4844270dda28ebb87051ffa9857c0eb8785318d4eece43aa8b9f3f7aa51833b5f42796f0",
            "e79395f193fbd7d4ec8a94d6c2943ff48245b74cb425efce63fb0f7723a624f6786c89174759faa04b2ccdd9db795bc79c8d9505ff8b3fccbcc12fc9a26412eb06971ef2ed04927c53753af9efd3837ff2a929325b156cccd6f4e325d9c335940f2977b2b8e8d6f2e4a78593058bb9fda813e31a569b0356457a637e912630e5",
        );
    }

    #[test]
    fn derives_second_vector() {
        check(
            42,
            "FEDCBA98-7654-3210-FEDC-BA9876543210",
            "405f6b59358894890c7c5685e2fe46b85aaed6ad64f4d0d23317b07917444badc8e3bb30800e7d",
            "6905f9027663b0b6bba2fc5cda79d46d13339705a9de7ffbed2f2aeeff1778b66fe3cda1b5a990955a0f0c9a2bfb53d77fe0b76c84dbb7683a7570094263b17d87bfe6057b177f43c3fa3da6cf3dc225376862749badb729ce41bad470a2e3fe51cbf142dae7f4e9835f9d48cfa591e128ab19c1ec31bb5fb19ebc4a5ef82196",
        );
    }

    #[test]
    fn rejects_malformed_uuid() {
        for uuid in [
            "",
            "01234567-89AB-CDEF-0123-456789ABCDE",
            "01234567-89AB-CDEF-0123-456789ABCDEFF",
            "01234567-89AB-CDEF-0123-456789ABCDEG",
            "01234567-89AB-CDEF-0123-456789ABCDÉ",
        ] {
            assert_eq!(PlatformUuid::new(uuid), None, "{uuid}");
        }
    }

    const IOREG: &str = r#"+-o Synthetic  <class IOPlatformExpertDevice, id 0x100000001, registered, matched, active, busy 0 (1 ms), retain 30>
    {
      "IOPlatformSerialNumber" = "SYNTHETIC00"
      "compatible" = <"Synthetic1,1">
      "IOPlatformUUID" = "01234567-89AB-CDEF-0123-456789ABCDEF"
      "model" = <"Synthetic1,1">
    }
"#;

    #[test]
    fn ioreg_output_yields_platform_uuid() {
        assert_eq!(
            parse_ioreg(IOREG),
            PlatformUuid::new("01234567-89AB-CDEF-0123-456789ABCDEF")
        );
    }

    #[test]
    fn ioreg_output_without_uuid_yields_none() {
        let without: String = IOREG
            .lines()
            .filter(|line| !line.contains("IOPlatformUUID"))
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(parse_ioreg(&without), None);
        assert_eq!(parse_ioreg(""), None);
        assert_eq!(
            parse_ioreg(r#"      "IOPlatformUUID" = "not-a-uuid""#),
            None
        );
    }

    #[test]
    fn key_debug_hides_value() {
        let uuid = PlatformUuid::new("01234567-89AB-CDEF-0123-456789ABCDEF").unwrap();
        let (_, key) = derive(UserId(123456789), &uuid);
        assert!(!format!("{key:?}").contains(&key.0));
    }
}
