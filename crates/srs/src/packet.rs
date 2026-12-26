//! A voice packet, as it goes over UDP: little-endian, one Opus packet of 40 ms, the frequencies it is sent on, and who sends it.

/// Identifies a client: 22 ASCII letters.
pub type Guid = [u8; 22];

/// Two frequencies closer than this are the same one.
const SAME_FREQUENCY_HZ: f64 = 500.0;
const HEADER: usize = 6;
const FREQUENCY: usize = 10;
/// Unit, number, relays, then who spoke first and who sends.
const TAIL: usize = 4 + 8 + 1 + 22 + 22;

pub const AM: u8 = 0;
pub const FM: u8 = 1;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Tuning {
    pub frequency_hz: f64,
    pub is_fm: bool,
}

impl Tuning {
    /// "251", "251.000" or "30.5 FM", in MHz.
    pub fn parse(text: &str) -> Option<Tuning> {
        let text = text.trim().to_ascii_uppercase();
        let (number, is_fm) = match text.strip_suffix("FM") {
            Some(number) => (number, true),
            None => (text.strip_suffix("AM").unwrap_or(&text), false),
        };
        let frequency_mhz: f64 = number.trim().parse().ok()?;
        (1.0..=1000.0).contains(&frequency_mhz).then(|| Tuning { frequency_hz: (frequency_mhz * 1e6).round(), is_fm })
    }

    pub(crate) fn modulation(self) -> u8 {
        if self.is_fm { FM } else { AM }
    }
}

/// One of the frequencies a packet is sent on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sent {
    pub frequency_hz: f64,
    pub modulation: u8,
    /// Not 0: only who has this key hears it.
    pub key: u8,
}

impl Sent {
    pub fn is_on(&self, tuning: &Tuning) -> bool {
        (self.frequency_hz - tuning.frequency_hz).abs() < SAME_FREQUENCY_HZ && self.modulation == tuning.modulation()
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Packet<'a> {
    pub audio: &'a [u8],
    pub sent_on: Vec<Sent>,
    pub unit_id: u32,
    /// One more for each packet of a client.
    pub number: u64,
    /// Who spoke; the last 22 bytes are those of who relays it, usually the same.
    pub speaker: Guid,
}

impl<'a> Packet<'a> {
    /// None for what is not a voice packet, as the answer to a ping.
    pub fn parse(bytes: &'a [u8]) -> Option<Packet<'a>> {
        let length_at = |at: usize| Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?) as usize);
        let (audio_length, frequencies_length) = (length_at(2)?, length_at(4)?);
        let tail_at = HEADER + audio_length + frequencies_length;
        if bytes.len() != tail_at + TAIL || frequencies_length % FREQUENCY != 0 {
            return None;
        }
        let audio = &bytes[HEADER..HEADER + audio_length];
        let blocks = bytes[HEADER + audio_length..tail_at].chunks_exact(FREQUENCY);
        let sent_on = blocks.map(|block| Sent { frequency_hz: f64::from_le_bytes(block[..8].try_into().expect("8 bytes")), modulation: block[8], key: block[9] }).collect();
        let tail = &bytes[tail_at..];
        Some(Packet {
            audio,
            sent_on,
            unit_id: u32::from_le_bytes(tail[..4].try_into().expect("4 bytes")),
            number: u64::from_le_bytes(tail[4..12].try_into().expect("8 bytes")),
            speaker: tail[13..35].try_into().expect("22 bytes"),
        })
    }

    pub fn write(&self) -> Vec<u8> {
        let frequencies_length = self.sent_on.len() * FREQUENCY;
        let total = HEADER + self.audio.len() + frequencies_length + TAIL;
        let mut bytes = Vec::with_capacity(total);
        for length in [total, self.audio.len(), frequencies_length] {
            bytes.extend((length as u16).to_le_bytes());
        }
        bytes.extend(self.audio);
        for sent in &self.sent_on {
            bytes.extend(sent.frequency_hz.to_le_bytes());
            bytes.extend([sent.modulation, sent.key]);
        }
        bytes.extend(self.unit_id.to_le_bytes());
        bytes.extend(self.number.to_le_bytes());
        // never relayed
        bytes.push(0);
        bytes.extend(self.speaker);
        bytes.extend(self.speaker);
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_packet_is_laid_out_as_described_and_read_back() {
        let sent_on = vec![Sent { frequency_hz: 251e6, modulation: AM, key: 0 }];
        let packet = Packet { audio: &[7; 88], sent_on, unit_id: 0x0100_1200, number: 42, speaker: *b"ABCDEFGHIJKLMNOPQRSTUV" };
        let bytes = packet.write();
        // the example of docs/SRS.md
        assert_eq!((bytes.len(), &bytes[..6]), (161, [161, 0, 88, 0, 10, 0].as_slice()));
        assert_eq!((f64::from_le_bytes(bytes[94..102].try_into().unwrap()), bytes[104], bytes[108], bytes[117], bytes[139]), (251e6, 0, 42, b'A', b'A'));
        assert_eq!(Packet::parse(&bytes), Some(packet));
    }

    #[test]
    fn what_is_no_packet_is_refused() {
        assert_eq!(Packet::parse(b"ABCDEFGHIJKLMNOPQRSTUV"), None);
        let bytes = Packet { audio: &[1, 2, 3], sent_on: Vec::new(), unit_id: 0, number: 1, speaker: [b'A'; 22] }.write();
        for length in 0..bytes.len() {
            assert_eq!(Packet::parse(&bytes[..length]), None, "{length} bytes");
        }
        // lengths that say more than there is
        assert_eq!(Packet::parse(&[255; 200]), None);
    }

    #[test]
    fn frequencies_are_read_as_they_are_written() {
        let tuning = |frequency_hz: f64, is_fm: bool| Some(Tuning { frequency_hz, is_fm });
        assert_eq!(["251", " 251.000 ", "30.5 fm", "132.025AM"].map(Tuning::parse), [tuning(251e6, false), tuning(251e6, false), tuning(30.5e6, true), tuning(132.025e6, false)]);
        assert_eq!(["", "guard", "0", "2510", "-3", "nan"].map(Tuning::parse), [None; 6]);
        let sent = Sent { frequency_hz: 251e6 + 499.0, modulation: AM, key: 0 };
        assert!(sent.is_on(&tuning(251e6, false).unwrap()) && !sent.is_on(&tuning(251e6, true).unwrap()) && !sent.is_on(&tuning(251.001e6, false).unwrap()));
    }
}
