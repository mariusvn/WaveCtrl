//! The code that opens a session: where its host is, and on which side one comes in. Short enough to be read aloud. It hides an address from
//! a glance and tells a mistyped letter; it is not a secret, and does not pretend to be one.

use std::fmt;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::str::FromStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Code {
    /// Seen from outside; none when nobody knows it.
    pub public: Option<Ipv4Addr>,
    /// On the network of the host.
    pub local: Ipv4Addr,
    pub port: u16,
    /// Drawn for each side at each session: it chooses the side.
    pub key: [u8; 3],
}

/// Without I, L, O and U, which are taken for others.
const LETTERS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const BYTES: usize = 15;
const FORMAT: u8 = 1;
const START: &str = "WC";
/// Any number will do, as long as it never changes.
const STIR: u32 = 0x5741_5645;

fn check_of(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0x5a, |check: u8, byte| (check ^ byte).rotate_left(3).wrapping_mul(0x1d).wrapping_add(7))
}

/// The same bytes give the same code, and one that differs a little gives another one altogether.
fn stir(bytes: &mut [u8], check: u8) {
    let mut state = STIR ^ u32::from(check).wrapping_mul(0x0101_0101);
    for byte in bytes {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *byte ^= (state >> 24) as u8;
    }
}

impl Code {
    /// Where to look for the host, the nearest first.
    pub fn addresses(&self) -> Vec<SocketAddrV4> {
        let mut addresses = vec![SocketAddrV4::new(self.local, self.port)];
        addresses.extend(self.public.filter(|public| *public != self.local).map(|public| SocketAddrV4::new(public, self.port)));
        addresses
    }
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let mut bytes = [0; BYTES];
        bytes[0] = FORMAT;
        bytes[1..5].copy_from_slice(&self.public.unwrap_or(Ipv4Addr::UNSPECIFIED).octets());
        bytes[5..9].copy_from_slice(&self.local.octets());
        bytes[9..11].copy_from_slice(&self.port.to_be_bytes());
        bytes[11..14].copy_from_slice(&self.key);
        let check = check_of(&bytes[..BYTES - 1]);
        stir(&mut bytes[..BYTES - 1], check);
        bytes[BYTES - 1] = check;
        f.write_str(START)?;
        // 5 bits for each letter: 120 bits are 24 letters
        let bits = bytes.iter().fold(0_u128, |bits, byte| bits << 8 | u128::from(*byte));
        for place in 0..24 {
            if place % 4 == 0 {
                f.write_str("-")?;
            }
            let letter = LETTERS[(bits >> (115 - 5 * place) & 31) as usize];
            write!(f, "{}", char::from(letter))?;
        }
        Ok(())
    }
}

/// It is not one, or a letter is wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotACode;

impl FromStr for Code {
    type Err = NotACode;

    /// Whatever was pasted around it, in capitals or not, with or without its dashes.
    fn from_str(text: &str) -> Result<Code, NotACode> {
        let plain: String = text.to_uppercase().chars().filter(char::is_ascii_alphanumeric).collect();
        let letters = plain.strip_prefix(START).unwrap_or(&plain);
        if letters.len() != 24 {
            return Err(NotACode);
        }
        let mut bits = 0_u128;
        for letter in letters.bytes() {
            let letter = match letter {
                b'O' => b'0',
                b'I' | b'L' => b'1',
                other => other,
            };
            bits = bits << 5 | LETTERS.iter().position(|known| *known == letter).ok_or(NotACode)? as u128;
        }
        let mut bytes: [u8; BYTES] = std::array::from_fn(|place| (bits >> (112 - 8 * place)) as u8);
        let check = bytes[BYTES - 1];
        stir(&mut bytes[..BYTES - 1], check);
        if check_of(&bytes[..BYTES - 1]) != check || bytes[0] != FORMAT {
            return Err(NotACode);
        }
        let address = |start: usize| Ipv4Addr::new(bytes[start], bytes[start + 1], bytes[start + 2], bytes[start + 3]);
        Ok(Code {
            public: Some(address(1)).filter(|address| !address.is_unspecified()),
            local: address(5),
            port: u16::from_be_bytes([bytes[9], bytes[10]]),
            key: [bytes[11], bytes[12], bytes[13]],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: Code = Code { public: Some(Ipv4Addr::new(82, 65, 12, 200)), local: Ipv4Addr::new(192, 168, 1, 20), port: 10_320, key: [7, 8, 9] };

    #[test]
    fn a_code_is_read_back_however_it_was_pasted() {
        let text = CODE.to_string();
        assert!(text.len() == 32 && text.starts_with("WC-"), "{text}");
        for pasted in [text.clone(), text.to_lowercase(), text.replace('-', " "), format!("  {text}\n"), text[3..].to_string(), text.replace('0', "o").replace('1', "l")] {
            assert_eq!(pasted.parse(), Ok(CODE), "{pasted}");
        }
        let alone = Code { public: None, ..CODE };
        assert_eq!(alone.to_string().parse(), Ok(alone));
        assert_eq!(CODE.addresses().len() + alone.addresses().len(), 3);
    }

    #[test]
    fn a_wrong_letter_is_nearly_always_told() {
        let text = CODE.to_string();
        let mut wrong = 0;
        let mut told = 0;
        for place in 3..text.len() {
            for letter in LETTERS {
                let mut typed = text.clone().into_bytes();
                if typed[place] == b'-' || typed[place] == *letter {
                    continue;
                }
                typed[place] = *letter;
                wrong += 1;
                told += u32::from(String::from_utf8(typed).unwrap().parse::<Code>().is_err());
            }
        }
        assert!(told * 100 >= wrong * 99, "{told} of {wrong}");
        assert!(["", "WC-1234", "hello", "WC-UUUU-UUUU-UUUU-UUUU-UUUU-UUUU"].iter().all(|text| text.parse::<Code>().is_err()));
    }

    /// Nobody reads an address in it, nor sees that two of them are for the same host.
    #[test]
    fn two_sides_have_codes_that_look_nothing_alike() {
        let (blue, red) = (CODE.to_string(), Code { key: [200, 1, 2], ..CODE }.to_string());
        let same = blue.bytes().zip(red.bytes()).skip(3).filter(|(a, b)| a == b && *a != b'-').count();
        assert!(same < 8, "{blue} {red}");
    }
}
