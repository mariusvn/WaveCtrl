//! The user's own profiles, all in one file. A file that cannot be read is kept beside before anything is written in its place.

use i18n::tr;
use scope::label::LabelProfile;
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub const FILE_NAME: &str = "profiles.ron";

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct ProfileFile {
    profiles: Vec<LabelProfile>,
}

/// A profile of the user.
#[derive(Clone, PartialEq, Debug)]
pub struct Own {
    pub now: LabelProfile,
    /// As it is in the file; none until it is saved once.
    pub saved: Option<LabelProfile>,
    /// Name of the profile it was made from, to go back to.
    pub copied_from: String,
}

impl Own {
    pub fn is_changed(&self) -> bool {
        self.saved.as_ref() != Some(&self.now)
    }
}

#[derive(Default)]
pub struct Library {
    pub own: Vec<Own>,
    /// None: nothing is written.
    path: Option<PathBuf>,
    /// Why nothing may be written, when the user must know.
    refusal: Option<String>,
}

impl Library {
    /// Also returns what to tell the user when the file is damaged.
    pub fn open(path: Option<PathBuf>) -> (Library, Option<String>) {
        let Some(path) = path else { return (Library::default(), None) };
        let error = match read(&path) {
            Ok(profiles) => {
                let mut library = Library { path: Some(path), ..Library::default() };
                for mut profile in profiles {
                    profile.name = library.free_name(&profile.name);
                    library.own.push(Own { now: profile.clone(), saved: Some(profile), copied_from: String::new() });
                }
                return (library, None);
            }
            Err(error) => error,
        };
        match keep_aside(&path) {
            Ok(aside) => {
                let message = tr!("The label profiles could not be read, their file is kept as {file}: {error}", file = aside.display(), error = error);
                (Library { path: Some(path), ..Library::default() }, Some(message))
            }
            Err(_) => {
                let message = tr!("The label profiles could not be read, so none will be saved: {error}", error = error);
                (Library { refusal: Some(message.clone()), ..Library::default() }, Some(message))
            }
        }
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        self.own.iter().position(|own| own.now.name == name)
    }

    /// `wanted`, or with a number behind it when another profile has that name.
    pub fn free_name(&self, wanted: &str) -> String {
        let built_in = LabelProfile::built_in();
        let is_taken = |name: &str| {
            let is_same = |profile: &LabelProfile| profile.name == name;
            name.is_empty() || built_in.iter().any(is_same) || self.own.iter().any(|own| is_same(&own.now) || own.saved.as_ref().is_some_and(is_same))
        };
        if !is_taken(wanted) {
            return wanted.to_string();
        }
        // "Night, mine 2" is followed by "Night, mine 3"
        let stem = wanted.trim_end_matches(|character: char| character.is_ascii_digit());
        let stem = if stem.len() < wanted.len() && stem.ends_with(' ') { stem } else { wanted }.trim();
        (2..).map(|number| format!("{stem} {number}").trim().to_string()).find(|name| !is_taken(name)).expect("numbers do not end")
    }

    pub fn save(&mut self, index: usize) -> Result<(), String> {
        let own = &mut self.own[index];
        let former = own.saved.replace(own.now.clone());
        let written = self.write();
        if written.is_err() {
            self.own[index].saved = former;
        }
        written
    }

    pub fn delete(&mut self, index: usize) -> Result<(), String> {
        let own = self.own.remove(index);
        if own.saved.is_some()
            && let Err(error) = self.write()
        {
            self.own.insert(index, own);
            return Err(error);
        }
        Ok(())
    }

    fn write(&self) -> Result<(), String> {
        if let Some(refusal) = &self.refusal {
            return Err(refusal.clone());
        }
        let Some(path) = &self.path else { return Ok(()) };
        let file = ProfileFile { profiles: self.own.iter().filter_map(|own| own.saved.clone()).collect() };
        // one line for each field, so that the file can be read
        let text = ron::ser::to_string_pretty(&file, ron::ser::PrettyConfig::new().depth_limit(7)).map_err(|error| error.to_string())?;
        replace(path, text.as_bytes()).map_err(|error| format!("{}: {error}", path.display()))
    }
}

fn read(path: &Path) -> Result<Vec<LabelProfile>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.to_string()),
    };
    let mut profiles = ron::from_str::<ProfileFile>(&text).map_err(|error| error.to_string())?.profiles;
    for profile in &mut profiles {
        // written by hand, it could make every label unreadable
        profile.label_size = if profile.label_size.is_finite() { profile.label_size.clamp(8.0, 30.0) } else { LabelProfile::default().label_size };
    }
    Ok(profiles)
}

fn with_suffix(path: &Path, suffix: impl AsRef<OsStr>) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

/// Whole or not at all: a power cut leaves the former file.
fn replace(path: &Path, content: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let temporary = with_suffix(path, ".tmp");
    let mut file = std::fs::File::create(&temporary)?;
    file.write_all(content)?;
    file.sync_all()?;
    // Windows does not rename a file that is open
    drop(file);
    std::fs::rename(&temporary, path)
}

/// Copies a damaged file beside itself, never over another one.
fn keep_aside(path: &Path) -> io::Result<PathBuf> {
    let damaged = std::fs::read(path)?;
    let mut number = 1;
    loop {
        let aside = with_suffix(path, if number == 1 { ".bak".to_string() } else { format!(".{number}.bak") });
        match std::fs::read(&aside) {
            Ok(kept) if kept == damaged => return Ok(aside),
            Ok(_) => number += 1,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                std::fs::write(&aside, &damaged)?;
                return Ok(aside);
            }
            Err(error) => return Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scope::label::{LabelKind, LabelSize};

    /// A folder of its own for each test, emptied first.
    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("wavectrl-profiles-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        folder
    }

    fn own(profile: LabelProfile) -> Own {
        Own { now: profile, saved: None, copied_from: "Night".into() }
    }

    #[test]
    fn a_saved_profile_comes_back_the_same() {
        let folder = folder("saved");
        let path = folder.join(FILE_NAME);
        let (mut library, problem) = Library::open(Some(path.clone()));
        assert!(library.own.is_empty() && problem.is_none());
        let mut mine = LabelProfile { name: "Night, mine".into(), label_size: 13.5, ..LabelProfile::american_terminal() };
        mine.style_mut(LabelKind::Assumed).lines_mut(LabelSize::Normal)[0][0].prefix = "“é”".into();
        library.own.push(own(mine.clone()));
        library.own.push(own(LabelProfile { name: "never saved".into(), ..LabelProfile::night() }));
        library.save(0).unwrap();
        assert!(!library.own[0].is_changed() && library.own[1].is_changed());
        let (again, problem) = Library::open(Some(path.clone()));
        assert!(problem.is_none());
        assert_eq!(again.own.iter().map(|own| &own.now).collect::<Vec<_>>(), [&mine]);
        // the second save replaces the file
        library.delete(0).unwrap();
        assert!(Library::open(Some(path)).0.own.is_empty());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_damaged_file_is_kept() {
        let folder = folder("damaged");
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join(FILE_NAME);
        for (damaged, kept) in [("(profiles: [(name: \"Mine\"", "profiles.ron.bak"), ("other", "profiles.ron.2.bak")] {
            std::fs::write(&path, damaged).unwrap();
            let (mut library, problem) = Library::open(Some(path.clone()));
            assert!(library.own.is_empty() && problem.is_some());
            library.own.push(own(LabelProfile { name: "new".into(), ..LabelProfile::night() }));
            library.save(0).unwrap();
            assert_eq!(std::fs::read_to_string(folder.join(kept)).unwrap(), damaged);
            assert_eq!(Library::open(Some(path.clone())).0.own.len(), 1);
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn names_are_never_shared() {
        let mut library = Library::default();
        assert_eq!(library.free_name("Night"), "Night 2");
        assert_eq!(library.free_name("Mine"), "Mine");
        library.own.push(own(LabelProfile { name: "Mine".into(), ..LabelProfile::night() }));
        library.own.push(own(LabelProfile { name: "Mine 2".into(), ..LabelProfile::night() }));
        assert_eq!(library.free_name("Mine"), "Mine 3");
        assert_eq!(library.free_name("Mine 2"), "Mine 3");
        assert_eq!(library.free_name(""), "2");
    }
}
