# wavectrl-plugin

Write a plugin for [WaveCtrl](https://github.com/mariusvn/WaveCtrl), air traffic control for DCS World: a panel, a tool, an alert, a screen. A
plugin is one `.wasm` file. It sees what the controller sees and nothing more, and if it crashes, the radar does not notice.

```rust,ignore
use wavectrl_plugin::prelude::*;

#[derive(Default)]
struct Hello;

impl Plugin for Hello {
    const ABOUT: About = About::new("hello", "Hello");

    fn handle(&mut self, event: Event) {
        if let Event::PictureChanged = event {
            let mut panel = Panel::new("hello", "Hello");
            panel.pair("Aircraft", &picture::contacts().len().to_string(), Tone::Normal);
            panel.show();
        }
    }
}
wavectrl_plugin::export!(Hello);
```

The [guide](https://github.com/mariusvn/WaveCtrl/blob/main/docs/WRITING_PLUGINS.md) says the rest.

MIT license.
