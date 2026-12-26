//! The user's own profiles, all in one file. A damaged one is kept beside before anything is written in its place, and what another window
//! wrote meanwhile stays in it.

use crate::saved_session::{READ_PATIENCE, lock, move_aside, read_patiently, with_suffix, write_whole};
use i18n::tr;
use scope::label::LabelProfile;
use serde::{Deserialize, Serialize};
use std::io;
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
    /// What the file held when this window last read or wrote it: the rest comes from another one.
    known: Vec<LabelProfile>,
}

impl Library {
    /// Also returns what to tell the user when the file is damaged.
    pub fn open(path: Option<PathBuf>) -> (Library, Option<String>) {
        let Some(path) = path else { return (Library::default(), None) };
        let mut library = Library { path: Some(path.clone()), ..Library::default() };
        let not_read = |error: String| tr!("The label profiles could not be read: {error}", error = error);
        let bytes = match read_patiently(&path, READ_PATIENCE) {
            Ok(bytes) => bytes,
            // nothing is written over it: each save reads it first
            Err(error) => return (library, Some(not_read(error.to_string()))),
        };
        let error = match profiles_in(bytes.as_deref()) {
            Ok(profiles) => {
                for profile in &profiles {
                    library.add_saved(profile);
                }
                library.known = profiles;
                return (library, None);
            }
            Err(error) => error,
        };
        let _lock = lock(&with_suffix(&path, ".lock"));
        let message = match move_aside(&path) {
            Ok(Some(aside)) => tr!("The label profiles could not be read, their file is kept as {file}: {error}", file = aside.display(), error = error),
            Ok(None) | Err(_) => not_read(error),
        };
        (library, Some(message))
    }

    fn add_saved(&mut self, profile: &LabelProfile) {
        let profile = LabelProfile { name: self.free_name(&profile.name), ..profile.clone() };
        self.own.push(Own { now: profile.clone(), saved: Some(profile), copied_from: String::new() });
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

    /// Adds the profiles of a file written by `export`, under free names, and saves them. Returns the place of the first one.
    pub fn import(&mut self, path: &Path) -> Result<usize, String> {
        let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
        let profiles = profiles_in(Some(bytes.as_slice()))?;
        if profiles.is_empty() {
            return Err(tr!("it is empty").to_string());
        }
        let first = self.own.len();
        for profile in profiles {
            let name = self.free_name(&profile.name);
            self.own.push(Own { now: LabelProfile { name, ..profile }, saved: None, copied_from: String::new() });
        }
        // what cannot be saved now is still there, and says that it is not saved; the first one may move when another window wrote some too
        let name = self.own[first].now.name.clone();
        for index in first..self.own.len() {
            self.save(index)?;
        }
        Ok(self.find(&name).unwrap_or(first))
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

    fn write(&mut self) -> Result<(), String> {
        let Some(path) = self.path.clone() else { return Ok(()) };
        let told = |error: io::Error| format!("{}: {error}", path.display());
        let _lock = lock(&with_suffix(&path, ".lock"));
        let bytes = read_patiently(&path, READ_PATIENCE).map_err(told)?;
        let on_disk = match profiles_in(bytes.as_deref()) {
            Ok(profiles) => profiles,
            Err(error) => {
                log::warn!("{}: {error}", path.display());
                move_aside(&path).map_err(told)?;
                Vec::new()
            }
        };
        self.take_in(on_disk);
        let file = ProfileFile { profiles: self.own.iter().filter_map(|own| own.saved.clone()).collect() };
        write_whole(&path, file.text()?.as_bytes()).map_err(told)?;
        self.known = file.profiles;
        Ok(())
    }

    /// Adds what another window wrote since this one last knew the file. New ones go at the end: the others keep their places.
    fn take_in(&mut self, on_disk: Vec<LabelProfile>) {
        for theirs in &on_disk {
            if self.known.contains(theirs) || self.own.iter().any(|own| own.saved.as_ref() == Some(theirs)) {
                continue;
            }
            // changed there and not here: it is the same one
            let is_theirs = |own: &Own| own.saved.as_ref().is_some_and(|saved| saved.name == theirs.name && self.known.contains(saved));
            match self.own.iter().position(is_theirs) {
                Some(index) => {
                    let own = &mut self.own[index];
                    if !own.is_changed() {
                        own.now = theirs.clone();
                    }
                    own.saved = Some(theirs.clone());
                }
                None => self.add_saved(theirs),
            }
        }
        self.known = on_disk;
    }
}

impl ProfileFile {
    /// One line for each field, so that the file can be read.
    fn text(&self) -> Result<String, String> {
        ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::new().depth_limit(7)).map_err(|error| error.to_string())
    }
}

/// One profile in a file of its own, whole: its theme, its letters, its symbols and every label. It is made as `profiles.ron` is.
pub fn export(profile: &LabelProfile, path: &Path) -> Result<(), String> {
    let text = ProfileFile { profiles: vec![profile.clone()] }.text()?;
    write_whole(path, text.as_bytes()).map_err(|error| format!("{}: {error}", path.display()))
}

/// None: there is no file yet.
fn profiles_in(bytes: Option<&[u8]>) -> Result<Vec<LabelProfile>, String> {
    let Some(bytes) = bytes else { return Ok(Vec::new()) };
    let mut profiles = ron::de::from_bytes::<ProfileFile>(bytes).map_err(|error| error.to_string())?.profiles;
    for profile in &mut profiles {
        // written by hand, it could make every label unreadable
        profile.label_size = if profile.label_size.is_finite() { profile.label_size.clamp(8.0, 30.0) } else { LabelProfile::default().label_size };
    }
    Ok(profiles)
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
    fn two_windows_keep_the_profiles_of_both() {
        let folder = folder("two-windows");
        let path = folder.join(FILE_NAME);
        let open = || Library::open(Some(path.clone())).0;
        let named = |name: &str| own(LabelProfile { name: name.into(), ..LabelProfile::night() });
        let names = |library: &Library| library.own.iter().map(|own| own.now.name.clone()).collect::<Vec<_>>();
        let mut one = open();
        one.own.push(named("Shared"));
        one.own.push(named("Gone"));
        one.save(0).and_then(|()| one.save(1)).unwrap();
        let (mut one, mut other) = (open(), open());
        one.own[0].now.label_size = 14.0;
        one.own.push(named("Mine"));
        one.save(0).and_then(|()| one.save(2)).and_then(|()| one.delete(1)).unwrap();
        // the same name, chosen there too
        other.own.push(Own { now: LabelProfile { label_size: 20.0, ..named("Mine").now }, ..named("Mine") });
        other.save(2).unwrap();
        assert_eq!(names(&other), ["Shared", "Gone", "Mine", "Mine 2"]);
        assert!(other.own[0].now.label_size == 14.0 && !other.own[0].is_changed());
        let sizes: Vec<f32> = open().own.iter().map(|own| own.now.label_size).collect();
        assert_eq!(sizes[..3], [14.0, 12.5, 20.0]);
        assert_eq!(names(&open()).len(), 4);
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// What `docs/FORMATS.md` shows is what people copy.
    #[test]
    fn the_examples_of_the_documentation_are_read() {
        // Git may write it with the line ends of Windows
        let page = include_str!("../../../../docs/FORMATS.md").replace('\r', "");
        let examples: Vec<&str> = page.split("```ron\n").skip(1).filter_map(|rest| rest.split("```").next()).collect();
        let [exercise, profiles] = examples[..] else { panic!("{} examples", examples.len()) };
        let exercise: picture::exercise::Exercise = ron::from_str(exercise).unwrap();
        assert_eq!((exercise.plans.len(), exercise.commands.len()), (2, 4));
        assert_eq!(profiles_in(Some(profiles.as_bytes())).unwrap()[0].name, "Mine");
    }

    #[test]
    fn a_file_that_cannot_be_read_is_never_covered() {
        let folder = folder("unreadable");
        let path = folder.join(FILE_NAME);
        // a folder in its place: it is there, and no system reads it
        std::fs::create_dir_all(&path).unwrap();
        let (mut library, problem) = Library::open(Some(path.clone()));
        library.own.push(own(LabelProfile { name: "new".into(), ..LabelProfile::night() }));
        assert!(problem.is_some() && library.save(0).is_err() && library.own[0].is_changed() && path.is_dir());
        // readable at last: both are there
        std::fs::remove_dir(&path).unwrap();
        let mut former = Library::open(Some(path.clone())).0;
        former.own.push(own(LabelProfile { name: "former".into(), ..LabelProfile::night() }));
        former.save(0).unwrap();
        library.save(0).unwrap();
        assert_eq!(Library::open(Some(path)).0.own.len(), 2);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_profile_goes_from_one_to_another_in_a_file() {
        let folder = folder("shared");
        std::fs::create_dir_all(&folder).unwrap();
        let shared = folder.join("Mine.ron");
        let mine = LabelProfile { name: "Mine".into(), label_size: 14.0, ..LabelProfile::air_defence() };
        export(&mine, &shared).unwrap();
        let (mut library, _) = Library::open(Some(folder.join(FILE_NAME)));
        assert_eq!((library.import(&shared), library.import(&shared)), (Ok(0), Ok(1)));
        assert_eq!((&library.own[0].now, library.own[1].now.name.as_str(), library.own[1].is_changed()), (&mine, "Mine 2", false));
        assert_eq!(Library::open(Some(folder.join(FILE_NAME))).0.own.len(), 2);
        std::fs::write(&shared, "(profiles: [])").unwrap();
        assert!(library.import(&shared).is_err() && library.import(&folder.join("none.ron")).is_err());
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
