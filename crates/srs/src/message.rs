//! What goes over TCP: one JSON object for each line.

use crate::link::Channel;
use crate::packet::Guid;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;

/// The version this crate was written for; servers refuse those before 1.9.
const VERSION: &str = "2.5.0.0";
/// Radio 0 is the intercom.
const RADIOS: usize = 11;
/// What clients that fly nothing say.
pub const UNIT_ID: u32 = 100_000_001;

pub const SYNC: u8 = 2;
pub const RADIO_UPDATE: u8 = 3;
pub const DISCONNECT: u8 = 5;
pub const VERSION_MISMATCH: u8 = 6;
pub const PASSWORD: u8 = 7;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Coalition {
    /// Nobody's side: also a player alone in their mission.
    #[default]
    None,
    Red,
    Blue,
}

impl Coalition {
    fn of(number: i64) -> Coalition {
        match number {
            1 => Coalition::Red,
            2 => Coalition::Blue,
            _ => Coalition::None,
        }
    }
}

#[derive(Deserialize, Default, Debug)]
#[serde(rename_all = "PascalCase", default)]
pub struct Message {
    pub msg_type: u8,
    pub client: Option<Client>,
    pub clients: Option<Vec<Client>>,
    pub server_settings: Option<HashMap<String, String>>,
}

/// A part that is absent has not changed.
#[derive(Deserialize, Default, Debug)]
#[serde(rename_all = "PascalCase", default)]
pub struct Client {
    pub client_guid: Option<String>,
    pub name: Option<String>,
    coalition: Option<i64>,
    pub radio_info: Option<RadioInfo>,
}

#[derive(Deserialize, Default, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct RadioInfo {
    pub unit: Option<String>,
    pub unit_id: u32,
    pub iff: Option<Iff>,
}

#[derive(Deserialize, Default, Debug)]
#[serde(default)]
pub struct Iff {
    /// 0: off.
    status: i64,
    /// 2: the aircraft has none that SRS can read, unless `status` says that it is on.
    control: i64,
    /// The four octal digits read as a decimal number; -1: off.
    mode3: i64,
}

impl Client {
    pub fn coalition(&self) -> Option<Coalition> {
        self.coalition.map(Coalition::of)
    }
}

impl Iff {
    pub fn is_known(&self) -> bool {
        self.status != 0 || self.control != 2
    }

    /// None: it answers no code.
    pub fn squawk(&self) -> Option<u16> {
        let is_octal = |code: &u16| *code <= 7777 && code.to_string().chars().all(|digit| digit < '8');
        u16::try_from(self.mode3).ok().filter(|code| self.status != 0 && is_octal(code))
    }
}

/// How the controller presents themself.
pub struct Introduction<'a> {
    pub guid: &'a Guid,
    pub name: &'a str,
    pub coalition: Coalition,
    pub channels: &'a [Channel],
}

impl Introduction<'_> {
    fn client(&self) -> Value {
        let off = json!({ "freq": 1.0, "secFreq": 1.0, "modulation": 3, "enc": false, "encKey": 0, "retransmit": false });
        let mut radios = vec![off; RADIOS];
        for (radio, channel) in radios.iter_mut().skip(1).zip(self.channels) {
            radio["freq"] = json!(channel.tuning.frequency_hz);
            radio["modulation"] = json!(channel.tuning.modulation());
        }
        let coalition = match self.coalition {
            Coalition::None => 0,
            Coalition::Red => 1,
            Coalition::Blue => 2,
        };
        json!({
            "ClientGuid": std::str::from_utf8(self.guid).expect("ASCII"),
            "Name": self.name,
            "Coalition": coalition,
            "AllowRecord": false,
            "Seat": 0,
            "RadioInfo": {
                "unit": "EAM",
                "unitId": UNIT_ID,
                "ambient": { "abType": "", "vol": 1.0 },
                "iff": { "control": 2, "mode1": -1, "mode2": -1, "mode3": -1, "mode4": false, "mic": -1, "status": 0 },
                "radios": radios,
            },
            // all zeros: unknown, so that nobody is out of its reach
            "LatLngPosition": { "lat": 0.0, "lng": 0.0, "alt": 0.0 },
        })
    }

    /// A line to send, its end included.
    pub fn line(&self, msg_type: u8, password: Option<&str>) -> String {
        let mut message = json!({ "MsgType": msg_type, "Version": VERSION, "Client": self.client() });
        if let Some(password) = password {
            message["ExternalAWACSModePassword"] = json!(password);
        }
        let mut line = String::new();
        for letter in message.to_string().chars() {
            // the server may cut a letter of several bytes in two
            if letter.is_ascii() {
                line.push(letter);
            } else {
                letter.encode_utf16(&mut [0; 2]).iter().for_each(|unit| line.push_str(&format!("\\u{unit:04x}")));
            }
        }
        line.push('\n');
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packet::Tuning;

    #[test]
    fn an_introduction_is_one_ascii_line_with_eleven_radios() {
        let channels = [Channel { tuning: Tuning::parse("251").unwrap(), is_listening: true, is_transmitting: false, volume: 1.0 }];
        let line = Introduction { guid: b"ABCDEFGHIJKLMNOPQRSTUV", name: "Tour d’Évreux 🗼", coalition: Coalition::Blue, channels: &channels }.line(SYNC, None);
        assert!(line.is_ascii() && line.ends_with('\n') && line.matches('\n').count() == 1);
        let read: Value = serde_json::from_str(&line).unwrap();
        let radios = read["Client"]["RadioInfo"]["radios"].as_array().unwrap();
        assert_eq!((radios.len(), &radios[1]["freq"], &radios[1]["modulation"], &radios[2]["modulation"]), (11, &json!(251e6), &json!(0), &json!(3)));
        assert_eq!((&read["Client"]["Name"], &read["Client"]["Coalition"]), (&json!("Tour d’Évreux 🗼"), &json!(2)));
    }

    /// As a server gave it for an F-16C of DCS.
    #[test]
    fn the_transponder_of_a_pilot_is_read() {
        let text = r#"{"MsgType":3,"Client":{"ClientGuid":"ABCDEFGHIJKLMNOPQRSTUV","Name":"P","Coalition":0,"Seat":0,"RadioInfo":{"ambient":{"abType":"f16","vol":0.15},
            "iff":{"control":2,"mic":-1,"mode1":-1,"mode2":-1,"mode3":77,"mode4":true,"status":1},"unit":"F-16C_50","unitId":16781824,"radios":[]}},"Version":"2.5.0.0"}"#;
        let client = serde_json::from_str::<Message>(text).unwrap().client.unwrap();
        let info = client.radio_info.as_ref().unwrap();
        assert_eq!((client.coalition(), info.unit_id, info.iff.as_ref().unwrap().squawk()), (Some(Coalition::None), 16_781_824, Some(77)));
        let squawk = |status, mode3| Iff { status, mode3, control: 0 }.squawk();
        assert_eq!([squawk(0, 4201), squawk(1, -1), squawk(2, 7700), squawk(1, 4281), squawk(1, 70_000)], [None, None, Some(7700), None, None]);
        assert!(Iff { status: 1, control: 2, mode3: 77 }.is_known() && !Iff { status: 0, control: 2, mode3: -1 }.is_known());
    }
}
