//! WaveCtrl's own French texts, one file per area; those of the shared crates are in Casing.

use i18n::Entries;

mod actions;
mod approach;
mod connect;
mod control;
mod coverage;
mod debrief;
mod editor;
mod inspector;
mod labels;
mod plugins;
mod preferences;
mod shared;
mod theatres;
mod welcome;
mod window;
mod work;

pub const CATALOGS: &[Entries] = &[
    actions::ENTRIES,
    approach::ENTRIES,
    connect::ENTRIES,
    control::ENTRIES,
    coverage::ENTRIES,
    debrief::ENTRIES,
    editor::ENTRIES,
    inspector::ENTRIES,
    labels::ENTRIES,
    plugins::ENTRIES,
    preferences::ENTRIES,
    shared::ENTRIES,
    theatres::ENTRIES,
    welcome::ENTRIES,
    window::ENTRIES,
    work::ENTRIES,
];

#[cfg(test)]
mod tests {
    #[test]
    fn every_ui_string_has_a_french_translation() {
        let crates_directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        i18n::check::assert_translated(crates_directory, super::CATALOGS);
    }
}
