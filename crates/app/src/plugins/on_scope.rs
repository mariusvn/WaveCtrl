//! What plugins draw on the scope, and their tools in the hand of the user.

use crate::app::App;
use crate::work::Tool;
use egui::{Color32, ImageSource, Pos2, Stroke};
use picture::Subject;
use picture::geometry::METRES_PER_NM;
use plugin::{Event, Mark, Pointer, Spot, Tone};
use scope::{Canvas, Theme};
use std::sync::Arc;
use ui::icons::icon;

/// Those of all plugins together: the strip has no more room in a low window.
const MOST_TOOLS: usize = 8;

/// On the scope: its themes have colours of their own.
fn color_of(theme: &Theme, tone: Tone) -> Color32 {
    match tone {
        Tone::Normal => theme.map_text,
        Tone::Weak => theme.ring_text,
        Tone::Accent => theme.speaking,
        Tone::Good => crate::widgets::GOOD,
        Tone::Caution => theme.caution,
        Tone::Alert => theme.conflict,
    }
}

/// Over the map, under the traffic.
pub fn draw(app: &App, canvas: &mut Canvas) {
    let (view, theme) = (&app.view, &app.theme);
    let on_screen = |spot: &Spot| -> Option<Pos2> {
        Some(view.to_screen(match spot {
            Spot::Place(place) => *place,
            Spot::Contact(subject) => crate::work::shown_position(app, &crate::control::find_contact(&app.session.as_ref()?.contacts, subject)?.track),
        }))
    };
    let mut draw = |mark: &Mark| -> Option<()> {
        match mark {
            Mark::Line { ends: [start, end], is_dashed, tone } => {
                let ends = [on_screen(start)?, on_screen(end)?];
                canvas.clipped_polyline(ends, Stroke::new(1.4_f32, color_of(theme, *tone)), is_dashed.then_some([6.0, 4.0]), view.rect);
            }
            Mark::Circle { centre, radius_m, tone } => {
                let radius = (radius_m / METRES_PER_NM) as f32 * view.points_per_nm();
                canvas.large_ring(on_screen(centre)?, radius, 1.4, color_of(theme, *tone), view.rect);
            }
            Mark::Area { limits, tone } => {
                let outline = limits.iter().chain(limits.first()).map(|place| view.to_screen(*place));
                canvas.clipped_polyline(outline, Stroke::new(1.4_f32, color_of(theme, *tone)), None, view.rect);
            }
            Mark::Text { at, text, tone } => {
                let at = on_screen(at)?;
                if view.is_visible(at, 300.0) {
                    canvas.text(at + egui::vec2(9.0, -7.0), text, theme.label_size - 0.5, true, color_of(theme, *tone));
                }
            }
        }
        Some(())
    };
    for installed in &app.plugins.installed {
        installed.plugin.read(|published| {
            for mark in published.shown.drawings.iter().flat_map(|drawing| &drawing.marks) {
                // attached to a contact that is lost: not drawn
                let _ = draw(mark);
            }
        });
    }
}

/// Of the tools that plugins offer, by the name that the contract gives them.
fn icon_of(name: &str) -> ImageSource<'static> {
    match name {
        "area" => icon!("area"),
        "conflict" => icon!("conflict"),
        "fuel" => icon!("fuel"),
        "locate" => icon!("locate"),
        "measure" => icon!("measure"),
        "node" => icon!("node"),
        "note" => icon!("note"),
        "pin" => icon!("pin"),
        "route" => icon!("route"),
        "warning" => icon!("warning"),
        _ => icon!("plugin"),
    }
}

/// For the strip on the left of the scope: the tool, its icon, and what is read when the mouse waits on it.
pub fn tools(app: &App) -> Vec<(Tool, ImageSource<'static>, String)> {
    let mut tools = Vec::new();
    for (index, installed) in app.plugins.installed.iter().enumerate() {
        installed.plugin.read(|published| {
            for (number, tool) in published.shown.tools.iter().enumerate() {
                let hint = if tool.hint.is_empty() { tool.name.clone() } else { format!("{}\n{}", tool.name, tool.hint) };
                tools.push((Tool::OfPlugin(index, number), icon_of(&tool.icon), hint));
            }
        });
    }
    tools.truncate(MOST_TOOLS);
    tools
}

/// Tells plugins which tool was taken or put back. Call it at each frame.
pub fn follow_tool(app: &mut App) {
    let id_of = |tool: Tool| {
        let Tool::OfPlugin(plugin, number) = tool else { return None };
        app.plugins.installed.get(plugin)?.plugin.read(|published| Some((plugin, published.shown.tools.get(number)?.id.clone())))
    };
    let in_hand = id_of(app.work.tool);
    if in_hand.is_none() && matches!(app.work.tool, Tool::OfPlugin(..)) {
        // its plugin was turned off, or stopped
        app.work.set_tool(Tool::Select);
    }
    if in_hand == app.plugins.told_tool {
        return;
    }
    let snapshot = Arc::new(super::snapshot(app));
    if let Some((plugin, id)) = app.plugins.told_tool.take()
        && let Some(installed) = app.plugins.installed.get(plugin)
    {
        installed.plugin.tell(Event::ToolEnded(id), snapshot.clone());
    }
    if let Some((plugin, id)) = &in_hand {
        app.plugins.installed[*plugin].plugin.tell(Event::ToolStarted(id.clone()), snapshot);
    }
    (app.plugins.told_tool, app.plugins.told_pointer) = (in_hand, None);
}

/// The mouse is there on the scope, with the tool of a plugin in hand. `click`: whether it is of the right button.
pub fn point(app: &mut App, at: Pos2, click: Option<bool>) {
    let Some((plugin, id)) = app.plugins.told_tool.clone() else { return };
    let on: Option<Subject> = app.traffic.hit(at).map(|hit| hit.subject);
    let pointer = Pointer { place: app.view.to_flat(at), contact: on };
    if click.is_none() && app.plugins.told_pointer.as_ref() == Some(&pointer) {
        return;
    }
    let snapshot = Arc::new(super::snapshot(app));
    let plugin = &app.plugins.installed[plugin].plugin;
    match click {
        Some(is_secondary) => plugin.tell(Event::ToolClicked { id, pointer: pointer.clone(), is_secondary }, snapshot),
        None => plugin.point(id, pointer.clone(), snapshot),
    }
    app.plugins.told_pointer = Some(pointer);
}
