//! A plugin to start from: it shows the fastest aircraft on the radar, above a speed that the user chooses.

use wavectrl_plugin::prelude::*;

struct MyPlugin {
    minimum_kt: f64,
}

impl Default for MyPlugin {
    fn default() -> MyPlugin {
        MyPlugin { minimum_kt: 300.0 }
    }
}

impl MyPlugin {
    fn show(&self) {
        // a radar needs two plots to give a speed: until then there is none
        let mut fast: Vec<(f64, Contact)> = picture::contacts().into_iter().filter_map(|contact| Some((contact.speed_kt?, contact))).filter(|(speed_kt, _)| *speed_kt >= self.minimum_kt).collect();
        fast.sort_by(|a, b| b.0.total_cmp(&a.0));

        let mut panel = Panel::new("fast", "Fast aircraft");
        panel.slider("minimum", "Above (kt)", self.minimum_kt, 100.0..=600.0);
        panel.table(&["Aircraft", "Knots"], fast.into_iter().map(|(speed_kt, contact)| Row::new([contact.name, format!("{speed_kt:.0}")]).about(contact.subject)));
        panel.show();
    }
}

impl Plugin for MyPlugin {
    const ABOUT: About = About::new("my-plugin", "My plugin").version(env!("CARGO_PKG_VERSION")).author("Me").summary("The fastest aircraft on the radar.");

    fn start(&mut self) {
        if let Some(kept) = store::get("minimum").and_then(|kept| kept.parse().ok()) {
            self.minimum_kt = kept;
        }
    }

    fn handle(&mut self, event: Event) {
        match event {
            Event::PictureChanged | Event::Jumped => self.show(),
            Event::SessionClosed => Panel::hide("fast"),
            Event::Changed { id, value } if id == "minimum" => {
                self.minimum_kt = value.number();
                let _ = store::set("minimum", &self.minimum_kt.to_string());
                self.show();
            }
            _ => {}
        }
    }
}

wavectrl_plugin::export!(MyPlugin);
