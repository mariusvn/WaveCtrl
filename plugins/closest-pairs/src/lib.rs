//! The example of the guide: the pairs of aircraft that are the closest to each other, in a panel.

use wavectrl_plugin::prelude::*;

struct ClosestPairs {
    maximum_nm: f64,
}

impl Default for ClosestPairs {
    fn default() -> ClosestPairs {
        ClosestPairs { maximum_nm: 10.0 }
    }
}

const SHOWN: usize = 8;

impl ClosestPairs {
    fn show(&self) {
        let is_french = language::current() == "fr";
        let say = |english: &'static str, french: &'static str| if is_french { french } else { english };
        let contacts = picture::contacts();
        let mut pairs = Vec::new();
        for (index, one) in contacts.iter().enumerate() {
            for other in &contacts[index + 1..] {
                let nm = distance_nm(one.position, other.position);
                if nm <= self.maximum_nm {
                    pairs.push((nm, one, other));
                }
            }
        }
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));

        let mut panel = Panel::new("pairs", say("Closest pairs", "Paires les plus proches"));
        panel.slider("maximum", say("Within (NM)", "À moins de (NM)"), self.maximum_nm, 1.0..=20.0);
        if pairs.is_empty() {
            panel.text(say("Nobody is that close", "Personne n'est si près"), Tone::Weak);
        } else {
            let height = |contact: &Contact| contact.altitude_ft.map(|feet| format!("{:03.0}", feet / 100.0)).unwrap_or("---".into());
            let row = |(nm, one, other): &(f64, &Contact, &Contact)| Row::new([one.name.clone(), other.name.clone(), format!("{} {}", height(one), height(other)), format!("{nm:.1}")]).about(one.subject.clone());
            panel.table(&[say("One", "L'un"), say("Other", "L'autre"), say("Levels", "Niveaux"), "NM"], pairs.iter().take(SHOWN).map(row));
        }
        panel.show();
    }
}

impl Plugin for ClosestPairs {
    const ABOUT: About = About::new("closest-pairs", "Closest pairs").version(env!("CARGO_PKG_VERSION")).author("WaveCtrl").summary("The aircraft that are the closest to each other.");

    fn start(&mut self) {
        if let Some(kept) = store::get("maximum").and_then(|kept| kept.parse().ok()) {
            self.maximum_nm = kept;
        }
    }

    fn handle(&mut self, event: Event) {
        match event {
            Event::PictureChanged | Event::Jumped => self.show(),
            Event::SessionClosed => Panel::hide("pairs"),
            Event::Changed { value, .. } => {
                self.maximum_nm = value.number().clamp(1.0, 20.0);
                // forgotten at the next start, at worst
                let _ = store::set("maximum", &self.maximum_nm.to_string());
                self.show();
            }
            _ => {}
        }
    }
}

wavectrl_plugin::export!(ClosestPairs);
