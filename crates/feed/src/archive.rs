//! The zip in which recordings are also shared.

use std::io::{Cursor, Read};

use crate::MAX_FILE_BYTES;

pub fn is_zip(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04")
}

/// The first entry named like a recording, else the first file.
pub fn recording_of(zip_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let could_not_open = |error: zip::result::ZipError| format!("could not open the zip: {error}");
    let mut archive = zip::ZipArchive::new(Cursor::new(zip_bytes)).map_err(could_not_open)?;

    let mut chosen_index = None;
    for index in 0..archive.len() {
        let name = archive.name_for_index(index).unwrap_or_default().to_ascii_lowercase();
        // macOS adds a shadow of every file there, with the same extension
        if name.ends_with('/') || name.starts_with("__macosx/") {
            continue;
        }
        if name.ends_with(".acmi") || name.ends_with(".txt") {
            chosen_index = Some(index);
            break;
        }
        chosen_index = chosen_index.or(Some(index));
    }
    let entry = archive.by_index(chosen_index.ok_or("the zip is empty")?).map_err(could_not_open)?;

    // the announced size may be a lie: it only saves reallocations, up to a point
    let mut content = Vec::with_capacity(entry.size().min(256 << 20) as usize);
    entry.take(MAX_FILE_BYTES + 1).read_to_end(&mut content).map_err(|error| format!("the zip is damaged: {error}"))?;
    if content.len() as u64 > MAX_FILE_BYTES {
        return Err("the recording in the zip is too large".into());
    }
    Ok(content)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in entries {
            writer.start_file(*name, SimpleFileOptions::default()).unwrap();
            writer.write_all(content).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn a_zip_reads_the_same_as_the_plain_file() {
        let plain = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/senaki.acmi")).unwrap();
        let zipped = zip_of(&[("readme.md", &b"hello"[..]), ("__MACOSX/._senaki.acmi", &b"shadow"[..]), ("Senaki.ACMI", &plain[..])]);
        assert!(is_zip(&zipped) && zipped.len() < plain.len());
        assert_eq!(crate::parse(&zipped), crate::parse(&plain));
    }

    #[test]
    fn the_first_file_is_taken_when_no_name_helps_and_damaged_zips_are_errors() {
        let zipped = zip_of(&[("recording", &b"first"[..]), ("other", &b"second"[..])]);
        assert_eq!(recording_of(&zipped).unwrap(), b"first");
        for length in 0..zipped.len() {
            let _ = recording_of(&zipped[..length]);
        }
        assert!(crate::parse(b"PK\x03\x04 and nothing else").is_err());
        assert!(recording_of(&zip_of(&[])).is_err());
    }
}
