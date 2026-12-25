//! What both sides say before the telemetry. Source: raia-software-inc.gitbook.io/tacview, "Real-Time Telemetry Public Protocol".
//!
//! Each side sends the names of two protocols with their versions, its own name, then an empty line (the host) or the hash of the
//! password (the client), and a zero. Nobody says why they refuse: they close the connection.

/// Told to the host. Neither the user nor their computer is named.
const CLIENT_NAME: &str = "WaveCtrl";
const STREAM_PROTOCOL: &str = "XtraLib.Stream.";
const TELEMETRY_PROTOCOL: &str = "Tacview.RealTimeTelemetry.";
const VERSION: &str = "0";

/// A greeting without an end is not one.
pub const MAX_GREETING_BYTES: usize = 4096;
const MAX_HOST_NAME_CHARS: usize = 60;

pub fn client_greeting(password_hash: &str) -> Vec<u8> {
    format!("{STREAM_PROTOCOL}{VERSION}\n{TELEMETRY_PROTOCOL}{VERSION}\n{CLIENT_NAME}\n{password_hash}\0").into_bytes()
}

#[derive(Debug, PartialEq, Eq)]
pub enum GreetingError {
    /// Something else listens there.
    NotTacview,
    /// "1": that of the protocol which we do not know.
    OtherVersion(String),
}

/// Reads the greeting of a host, without its final zero; returns the name it gives itself.
pub fn host_name(greeting: &[u8]) -> Result<String, GreetingError> {
    let text = String::from_utf8_lossy(greeting);
    let mut lines = text.split('\n').map(|line| line.trim_end_matches('\r'));
    for protocol in [STREAM_PROTOCOL, TELEMETRY_PROTOCOL] {
        let version = lines.next().and_then(|line| line.strip_prefix(protocol)).ok_or(GreetingError::NotTacview)?;
        if version != VERSION {
            return Err(GreetingError::OtherVersion(version.chars().filter(|letter| !letter.is_control()).take(20).collect()));
        }
    }
    let name = lines.next().unwrap_or_default();
    Ok(name.trim().chars().filter(|letter| !letter.is_control()).take(MAX_HOST_NAME_CHARS).collect())
}

/// In the order in which Tacview tries them: hosts of today compare the first one, older ones the second. Without a password both are
/// "0", which hosts ignore.
pub fn password_hashes(password: &str) -> [String; 2] {
    let bytes: Vec<u8> = password.encode_utf16().flat_map(u16::to_le_bytes).collect();
    [format!("{:x}", crc_64_we(&bytes)), format!("{:x}", crc_32(&bytes))]
}

fn crc_64_we(bytes: &[u8]) -> u64 {
    let crc = bytes.iter().fold(u64::MAX, |crc, &byte| {
        (0..8).fold(crc ^ u64::from(byte) << 56, |crc, _| if crc >> 63 == 1 { crc << 1 ^ 0x42f0_e1eb_a9ea_3693 } else { crc << 1 })
    });
    !crc
}

/// The usual one, of zip and Ethernet.
fn crc_32(bytes: &[u8]) -> u32 {
    let crc = bytes.iter().fold(u32::MAX, |crc, &byte| {
        (0..8).fold(crc ^ u32::from(byte), |crc, _| if crc & 1 == 1 { crc >> 1 ^ 0xedb8_8320 } else { crc >> 1 })
    });
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_are_hashed_as_documented() {
        // the values that define the two algorithms
        assert_eq!((crc_64_we(b"123456789"), crc_32(b"123456789")), (0x62ec_59e3_f1a4_f00a, 0xcbf4_3926));
        // the example of Tacview's documentation
        assert_eq!(password_hashes("test")[0], "38e095a027baf2bc");
        assert_eq!(password_hashes(""), ["0", "0"]);
    }

    #[test]
    fn a_greeting_names_the_host_or_is_refused() {
        assert_eq!(host_name(b"XtraLib.Stream.0\nTacview.RealTimeTelemetry.0\nCaucasus \x07night\n").as_deref(), Ok("Caucasus night"));
        assert_eq!(host_name(b"XtraLib.Stream.0\nTacview.RealTimeTelemetry.0").as_deref(), Ok(""));
        assert_eq!(host_name(b"XtraLib.Stream.0\nTacview.RealTimeTelemetry.1\nHost\n"), Err(GreetingError::OtherVersion("1".into())));
        for other in [&b""[..], b"HTTP/1.1 400 Bad Request\r\n", b"XtraLib.Stream.0\n", b"\xff\xfe\x00"] {
            assert_eq!(host_name(other), Err(GreetingError::NotTacview));
        }
    }

    #[test]
    fn nothing_of_the_user_is_told() {
        assert_eq!(client_greeting("0"), b"XtraLib.Stream.0\nTacview.RealTimeTelemetry.0\nWaveCtrl\n0\0");
    }
}
