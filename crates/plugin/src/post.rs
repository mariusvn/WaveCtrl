//! Carries messages from one plugin to the others. They never meet: each one runs apart, and gives its messages to the program.

use crate::{MOST_KEPT_MESSAGES, Plugin};
use std::collections::BTreeMap;

/// `topic`: the id of the plugin that sends it, then its own word: "tower-conditions/altimeter". Nobody can send in the name of another.
#[derive(Clone, Debug, PartialEq)]
pub struct Letter {
    pub topic: String,
    pub text: String,
}

#[derive(Default)]
pub struct Post {
    /// The last of each topic, for whoever comes later, while its sender runs.
    last: BTreeMap<String, String>,
    /// Of each plugin, in their order: which run it was, and what it listened to.
    listeners: Vec<(u32, Vec<String>)>,
}

/// "*/altimeter" is that of any plugin.
fn is_for(wanted: &str, topic: &str) -> bool {
    wanted == topic || wanted.strip_prefix("*/").is_some_and(|word| topic.split_once('/').is_some_and(|(_, its)| its == word))
}

impl Post {
    /// The plugins are not the same any more, or not in the same order.
    pub fn forget_listeners(&mut self) {
        self.listeners.clear();
    }

    /// Takes what each plugin sent since the last time to those that listen. Call it at each frame.
    pub fn carry(&mut self, plugins: &[&Plugin]) {
        self.listeners.resize_with(plugins.len(), Default::default);
        let ids: Vec<String> = plugins.iter().map(|plugin| plugin.read(|published| if published.is_running() { published.about.as_ref().map(|about| format!("{}/", about.id)) } else { None }).unwrap_or_default()).collect();
        self.last.retain(|topic, _| ids.iter().any(|id| !id.is_empty() && topic.starts_with(id.as_str())));
        for ((index, plugin), listener) in plugins.iter().enumerate().zip(&mut self.listeners) {
            let changed = plugin.read(|published| (published.run != listener.0 || published.shown.topics != listener.1).then(|| (published.run, published.shown.topics.clone())));
            let Some(now) = changed else { continue };
            let is_new = |topic: &str| now.1.iter().any(|wanted| is_for(wanted, topic)) && !(now.0 == listener.0 && listener.1.iter().any(|wanted| is_for(wanted, topic)));
            for (topic, text) in self.last.iter().filter(|(topic, _)| is_new(topic) && (ids[index].is_empty() || !topic.starts_with(&ids[index]))) {
                plugin.hear(Letter { topic: topic.clone(), text: text.clone() });
            }
            *listener = now;
        }
        for (sender, plugin) in plugins.iter().enumerate() {
            for letter in plugin.take_letters() {
                for (index, (_, topics)) in self.listeners.iter().enumerate() {
                    if index != sender && topics.iter().any(|wanted| is_for(wanted, &letter.topic)) {
                        plugins[index].hear(letter.clone());
                    }
                }
                if self.last.len() < MOST_KEPT_MESSAGES || self.last.contains_key(&letter.topic) {
                    self.last.insert(letter.topic, letter.text);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_topic_is_that_of_one_plugin_or_of_any() {
        assert!(is_for("tower/atis", "tower/atis") && is_for("*/atis", "tower/atis"));
        assert!(!is_for("*/atis", "tower/last/atis") && !is_for("atis", "tower/atis") && !is_for("other/atis", "tower/atis"));
    }
}
