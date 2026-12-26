//! What a plugin asked to show, drawn as the panels of the program are; but for a screen, that it draws itself.

use crate::control::draw;
use crate::widgets::{self, Cell, Column};
use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
use egui::{Align2, Color32, FontData, FontFamily, FontId, Rect, RichText, Sense, Stroke, Ui, Vec2};
use picture::Subject;
use plugin::{Event, Font, Panel, Screen, Shape, TextSide, Tone, Widget};
use std::collections::HashMap;
use ui::dialog::{self, ButtonKind};
use ui::theme;

#[derive(Default)]
pub struct State {
    /// What is being typed or dragged: the plugin hears of it once it is done, and must not take it back meanwhile.
    typed: Option<(egui::Id, String)>,
    /// The field that was just opened: it takes the keyboard once it is drawn. Given to one that is not there yet, the keyboard stops the
    /// program (accesskit).
    opened: Option<egui::Id>,
    /// None: this computer does not have it.
    fonts: HashMap<(Font, bool), Option<FontFamily>>,
}

/// What the user did there.
#[derive(Default)]
pub struct Done {
    pub events: Vec<Event>,
    pub selected: Option<Subject>,
}

fn color_of(tone: Tone) -> Color32 {
    match tone {
        Tone::Normal => theme::TEXT,
        Tone::Weak => theme::WEAK,
        Tone::Accent => theme::ACCENT,
        Tone::Good => widgets::GOOD,
        Tone::Caution => theme::WARN,
        Tone::Alert => theme::ERROR,
    }
}

const LABEL_WIDTH: f32 = 110.0;

/// `file`: that of the plugin, so that two of them never share what is typed.
pub fn show(state: &mut State, ui: &mut Ui, file: &str, panel: &Panel, selected: Option<&Subject>) -> Done {
    let mut done = Done::default();
    if let [Widget::Screen(screen)] = &panel.widgets[..] {
        draw_screen(state, ui, egui::Id::new(("plugin", file, &panel.id)), screen, &mut done);
        return done;
    }
    for (index, widget) in panel.widgets.iter().enumerate() {
        let id = |id: &str| egui::Id::new(("plugin", file, &panel.id, id));
        ui.push_id((file, &panel.id, index), |ui| match widget {
            // the width of the panel, as in ours
            Widget::Table { columns, rows } => table(ui, columns, rows, selected, &mut done),
            Widget::Pair(label, value, tone) => widgets::pair(ui, LABEL_WIDTH, label, value, color_of(*tone)),
            _ => drop(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                match widget {
                    Widget::Heading(text) => drop(ui.label(RichText::new(text).font(theme::semibold(12.0)).color(theme::MENU_TEXT))),
                    Widget::Text(text, tone) => drop(ui.add(egui::Label::new(RichText::new(text).color(color_of(*tone))).wrap())),
                    Widget::Button { id, label } => {
                        if dialog::button(ui, label, ButtonKind::Plain, true).clicked() {
                            done.events.push(Event::Clicked(id.clone()));
                        }
                    }
                    Widget::Toggle { id, label, is_on } => {
                        let mut is_ticked = *is_on;
                        if ui.checkbox(&mut is_ticked, label).changed() {
                            done.events.push(Event::Changed { id: id.clone(), value: is_ticked.to_string() });
                        }
                    }
                    Widget::Slider { id: name, label, value, minimum, maximum } => labelled(ui, label, |ui| {
                        let mine = id(name);
                        let mut number = typed(state, mine).and_then(|typed| typed.parse().ok()).unwrap_or(*value);
                        let slider = ui.add(egui::Slider::new(&mut number, *minimum..=*maximum).max_decimals(1));
                        if slider.changed() {
                            state.typed = Some((mine, number.to_string()));
                        }
                        if !slider.dragged() && !slider.has_focus() || slider.drag_stopped() || slider.lost_focus() {
                            finish(state, mine, name, &value.to_string(), &mut done);
                        }
                    }),
                    Widget::Field { id: name, label, value } => labelled(ui, label, |ui| {
                        let mine = id(name);
                        let mut text = typed(state, mine).unwrap_or(value).to_string();
                        let field = ui.add(egui::TextEdit::singleline(&mut text).desired_width(f32::INFINITY));
                        if field.changed() {
                            state.typed = Some((mine, text));
                        }
                        if field.lost_focus() {
                            finish(state, mine, name, value, &mut done);
                        }
                    }),
                    Widget::Table { .. } | Widget::Pair(..) | Widget::Screen(_) => {}
                }
            })),
        });
    }
    done
}

fn typed(state: &State, id: egui::Id) -> Option<&str> {
    state.typed.as_ref().filter(|(typed_in, _)| *typed_in == id).map(|(_, text)| text.as_str())
}

/// What was typed there goes to the plugin, if it is something new.
fn finish(state: &mut State, id: egui::Id, name: &str, former: &str, done: &mut Done) {
    if let Some((_, text)) = state.typed.take_if(|(typed_in, _)| *typed_in == id)
        && text != former
    {
        done.events.push(Event::Changed { id: name.to_string(), value: text });
    }
}

fn labelled(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(LABEL_WIDTH - 8.0, 20.0), Sense::hover());
        draw::put(ui, rect.left_center(), Align2::LEFT_CENTER, draw::cut(ui, label, draw::body(), theme::WEAK, rect.width()));
        add(ui);
    });
}

fn table(ui: &mut Ui, columns: &[String], rows: &[(Option<Subject>, Vec<String>)], selected: Option<&Subject>, done: &mut Done) {
    // a column of numbers goes to the right, as in ours
    let is_number = |column: usize| !rows.is_empty() && rows.iter().all(|(_, cells)| cells[column].is_empty() || cells[column].parse::<f64>().is_ok());
    let share = |column: usize| rows.iter().map(|(_, cells)| cells[column].chars().count()).chain([columns[column].chars().count()]).max().unwrap_or(1).clamp(3, 24) as f32 + 2.0;
    let heads: Vec<Column> = columns.iter().enumerate().map(|(index, title)| if is_number(index) { Column::right(title.clone(), share(index)) } else { Column::left(title.clone(), share(index)) }).collect();
    let cells: Vec<Vec<Cell>> = rows.iter().map(|(_, cells)| cells.iter().map(Cell::new).collect()).collect();
    let selected = selected.and_then(|selected| rows.iter().position(|(subject, _)| subject.as_ref() == Some(selected)));
    if let Some(row) = widgets::table(ui, &heads, &cells, selected) {
        done.selected = rows[row].0.clone();
    }
}

// ---------------- screens ----------------

/// Where systems keep them. They are read where they are, and go nowhere.
fn font_files(font: Font, is_bold: bool) -> [String; 2] {
    let (windows, macos) = match (font, is_bold) {
        (Font::Tahoma, false) => ("tahoma", "Tahoma"),
        (Font::Tahoma, true) => ("tahomabd", "Tahoma Bold"),
        (Font::Verdana, false) => ("verdana", "Verdana"),
        (Font::Verdana, true) => ("verdanab", "Verdana Bold"),
        (Font::Arial, false) => ("arial", "Arial"),
        (Font::Arial, true) => ("arialbd", "Arial Bold"),
        (Font::CourierNew, false) => ("cour", "Courier New"),
        (Font::CourierNew, true) => ("courbd", "Courier New Bold"),
    };
    let system = std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into());
    [format!(r"{system}\Fonts\{windows}.ttf"), format!("/System/Library/Fonts/Supplemental/{macos}.ttf")]
}

impl State {
    /// The one that a text asks for, once the window has it; until then, and without it, that of the program.
    fn family(&mut self, ctx: &egui::Context, font: Option<Font>, is_bold: bool) -> FontFamily {
        let usual = if is_bold { theme::semibold(12.0).family } else { FontFamily::Proportional };
        let Some(font) = font else { return usual };
        let family = self.fonts.entry((font, is_bold)).or_insert_with(|| {
            let bytes = font_files(font, is_bold).iter().find_map(|path| std::fs::read(path).ok())?;
            let name = format!("plugin-{font:?}-{is_bold}");
            let family = FontFamily::Name(name.as_str().into());
            ctx.add_font(FontInsert::new(&name, FontData::from_owned(bytes), vec![InsertFontFamily { family: family.clone(), priority: FontPriority::Highest }]));
            ctx.request_repaint();
            Some(family)
        });
        // one that was just added is there at the next frame, and egui does not forgive one that is not
        family.clone().filter(|family| ctx.fonts(|fonts| fonts.definitions().families.contains_key(family))).unwrap_or(usual)
    }
}

fn draw_screen(state: &mut State, ui: &mut Ui, its_id: egui::Id, screen: &Screen, done: &mut Done) {
    let scale = ui.available_width() / screen.width;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(screen.width, screen.height) * scale, Sense::hover());
    let at = |[x, y]: [f32; 2]| rect.min + Vec2::new(x, y) * scale;
    let area = |[x, y, width, height]: [f32; 4]| Rect::from_min_size(at([x, y]), Vec2::new(width, height) * scale);
    let color = |[red, green, blue]: [u8; 3]| Color32::from_rgb(red, green, blue);
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    for (index, shape) in screen.shapes.iter().enumerate() {
        match shape {
            Shape::Rectangle { place, radius, top, bottom } if top == bottom => drop(painter.rect_filled(area(*place), radius * scale, color(*top))),
            Shape::Rectangle { place, top, bottom, .. } => {
                let place = area(*place);
                let mut mesh = egui::Mesh::default();
                for (corner, its) in [(place.left_top(), top), (place.right_top(), top), (place.right_bottom(), bottom), (place.left_bottom(), bottom)] {
                    mesh.colored_vertex(corner, color(*its));
                }
                mesh.add_triangle(0, 1, 2);
                mesh.add_triangle(0, 2, 3);
                painter.add(mesh);
            }
            Shape::Line { from, to, width, color: its } => drop(painter.line_segment([at(*from), at(*to)], Stroke::new(width * scale, color(*its)))),
            Shape::Text { place, text, size, side, font, is_bold, color: its } => {
                let anchor = match side {
                    TextSide::Left => Align2::LEFT_CENTER,
                    TextSide::Middle => Align2::CENTER_CENTER,
                    TextSide::Right => Align2::RIGHT_CENTER,
                };
                let family = state.family(ui.ctx(), *font, *is_bold);
                painter.text(at(*place), anchor, text, FontId::new((size * scale).clamp(1.0, 400.0), family), color(*its));
            }
            Shape::Button { id, place } => {
                let response = ui.interact(area(*place).intersect(rect), ui.id().with(("screen-button", index)), Sense::click());
                response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, id));
                if response.is_pointer_button_down_on() {
                    painter.rect_filled(area(*place), 0.0, Color32::from_black_alpha(50));
                } else if response.hovered() {
                    painter.rect_filled(area(*place), 0.0, Color32::from_white_alpha(40));
                }
                if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    done.events.push(Event::Clicked(id.clone()));
                }
            }
            Shape::Field { id, place, value, size, side, font, is_bold } => {
                let (mine, place) = (its_id.with(id), area(*place).intersect(rect));
                let Some(mut text) = typed(state, mine).map(str::to_string) else {
                    let response = ui.interact(place, mine.with("closed"), Sense::click()).on_hover_cursor(egui::CursorIcon::Text);
                    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, id));
                    if response.hovered() {
                        painter.rect_stroke(place, 0.0, Stroke::new(1.0_f32, theme::FOCUS), egui::StrokeKind::Inside);
                    }
                    if response.clicked() {
                        state.typed = Some((mine, value.clone()));
                        state.opened = Some(mine);
                        ui.ctx().request_repaint();
                    }
                    continue;
                };
                let align = match side {
                    TextSide::Left => egui::Align::Min,
                    TextSide::Middle => egui::Align::Center,
                    TextSide::Right => egui::Align::Max,
                };
                let font = FontId::new((size * scale).clamp(6.0, 400.0), state.family(ui.ctx(), *font, *is_bold));
                // black on white, whatever the theme: it lies on what the plugin drew
                let field = egui::TextEdit::singleline(&mut text).id(mine).font(font).text_color(Color32::BLACK).background_color(Color32::WHITE);
                let response = ui.put(place, field.horizontal_align(align).vertical_align(egui::Align::Center).margin(egui::Margin::symmetric(2, 0)));
                let length = text.chars().count();
                state.typed = Some((mine, text));
                if state.opened.take_if(|opened| *opened == mine).is_some() {
                    response.request_focus();
                    // what one types takes the place of what was there
                    let mut edited = egui::TextEdit::load_state(ui.ctx(), mine).unwrap_or_default();
                    let ends = [0, length].map(egui::text::CCursor::new);
                    edited.cursor.set_char_range(Some(egui::text::CCursorRange::two(ends[0], ends[1])));
                    edited.store(ui.ctx(), mine);
                    response.request_focus();
                } else if !response.has_focus() {
                    if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                        state.typed = None;
                    }
                    finish(state, mine, id, value, done);
                }
            }
        }
    }
}
