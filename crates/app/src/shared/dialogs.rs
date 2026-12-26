//! Opening a session and its codes, joining one, choosing a position, leaving.

use super::{Hosting, problem_text};
use crate::action::Action;
use crate::app::App;
use crate::connect::field;
use crate::control::draw;
use crate::widgets;
use egui::{Align2, Key, Margin, RichText, Sense, Stroke, Ui, Vec2, pos2};
use i18n::tr;
use picture::Position;
use together::{Ask, Code, Problem, Router, SIDES, Then};
use ui::dialog::{self, ButtonKind, DialogHeader};
use ui::icons::{self, icon};
use ui::theme;

const WIDTH: f32 = 480.0;
/// A whole code is read there, and compared by voice.
const CODES_WIDTH: f32 = 540.0;

pub enum Dialog {
    Open(OpenForm),
    /// Those of a session that is open.
    Codes,
    Join(JoinForm),
    Positions(PositionForm),
    Leave(LeaveForm),
    /// It ended without being asked to.
    Ended(Problem),
}

pub struct OpenForm {
    name: String,
    own_name: String,
    is_new: bool,
}

impl OpenForm {
    pub fn new(app: &App) -> OpenForm {
        OpenForm { name: app.session.as_ref().map(|session| session.title.clone()).unwrap_or_default(), own_name: app.shared.settings.name.clone(), is_new: true }
    }
}

pub struct JoinForm {
    code: String,
    own_name: String,
    is_new: bool,
}

impl JoinForm {
    pub fn new(app: &App) -> JoinForm {
        JoinForm { code: String::new(), own_name: app.shared.settings.name.clone(), is_new: true }
    }
}

pub struct PositionForm {
    /// Codes of those one will hold, the main one first.
    chosen: Vec<String>,
    /// As they are typed, by the code of the position; that of the new one has none.
    frequencies: Vec<(String, String)>,
    /// One that is not in the list, held with the others.
    new_name: Option<String>,
    tunes_radio: bool,
    /// The flights of the positions one closes stay with them, for whoever opens them next, rather than follow.
    leaves_flights: bool,
}

impl PositionForm {
    /// None outside of a session.
    pub fn new(app: &App) -> Option<PositionForm> {
        let shared = super::view(app)?;
        let room = &shared.room;
        let held = room.member(shared.you).map(|member| member.positions.clone()).unwrap_or_default();
        let is_free = |code: &String| room.position(code).is_some() && room.holder(code).is_none_or(|member| member.id == shared.you);
        // the same as the last time on this map, when they are free
        let former = app.shared.settings.positions.iter().find(|(map, _)| *map == app.chart.name).map(|(_, codes)| codes.clone()).unwrap_or_default();
        let mut chosen: Vec<String> = if held.is_empty() { former } else { held };
        chosen.retain(is_free);
        Some(PositionForm { chosen, frequencies: Vec::new(), new_name: None, tunes_radio: !app.shared.leaves_radio, leaves_flights: false })
    }

    pub fn without(mut self, code: &str) -> PositionForm {
        self.chosen.retain(|chosen| chosen != code);
        self
    }

    /// Those that one holds and will not hold any more, with their flights.
    fn closed<'a>(&self, session: &crate::session::Session, shared: &'a crate::session::Shared) -> (Vec<&'a str>, usize) {
        let closed: Vec<&str> = shared.mine.iter().filter(|code| !self.chosen.contains(code)).map(String::as_str).collect();
        let is_theirs = |contact: &&picture::Contact| contact.work.handover.holder.as_deref().is_some_and(|holder| closed.contains(&holder));
        let flights = session.contacts.iter().filter(is_theirs).count();
        (closed, flights)
    }

    /// What is typed for this one, at first what everybody knows.
    fn frequency<'a>(&'a mut self, room: &together::Room, code: &str) -> &'a mut String {
        let index = self.frequencies.iter().position(|(known, _)| known == code).unwrap_or_else(|| {
            self.frequencies.push((code.to_string(), room.position(code).map(|position| position.frequency.clone()).unwrap_or_default()));
            self.frequencies.len() - 1
        });
        &mut self.frequencies[index].1
    }
}

#[derive(Default)]
pub struct LeaveForm {
    /// Who is offered the flights; none: they are free.
    to: Option<String>,
    is_chosen: bool,
}

/// What a dialog asks for once it is drawn.
enum Asked {
    Close,
    Open,
    CloseSession,
    AskRouter,
    Join,
    ConnectToServer,
    Positions,
    Work,
    Watch,
    Leave,
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(mut shown) = app.shared.dialog.take() else { return };
    let has_list = egui::Popup::is_any_open(ctx);
    let asked = match &mut shown {
        Dialog::Open(form) => open(app, ctx, form),
        Dialog::Codes => codes(app, ctx),
        Dialog::Join(form) => join(app, ctx, form),
        Dialog::Positions(form) => positions(app, ctx, form),
        Dialog::Leave(form) => leave(app, ctx, form),
        Dialog::Ended(problem) => ended(ctx, *problem),
    };
    let has_escaped = ctx.input(|input| input.key_pressed(Key::Escape)) && !has_list;
    match asked.or(has_escaped.then_some(Asked::Close)) {
        None => {
            // one that opened another does not come back over it
            app.shared.dialog.get_or_insert(shown);
        }
        Some(Asked::Close) => {
            // who gives up while the host is looked for
            if matches!(shown, Dialog::Join(_)) {
                app.shared.joining = None;
            }
        }
        Some(Asked::Open) => {
            if let Dialog::Open(form) = &shown {
                app.shared.settings.name = form.own_name.trim().to_string();
                let name = form.name.trim().to_string();
                super::host(app, ctx, &name, !app.is_automated());
                app.shared.dialog = Some(Dialog::Codes);
            }
        }
        Some(Asked::CloseSession) => super::leave(app),
        Some(Asked::AskRouter) => {
            let repaint = ctx.clone();
            if let Some(hosting) = &mut app.shared.hosting {
                hosting.ask_router_again(move || repaint.request_repaint());
            }
            app.shared.dialog = Some(shown);
        }
        Some(Asked::Join) => {
            if let Dialog::Join(form) = &shown
                && let Ok(code) = form.code.parse::<Code>()
            {
                app.shared.settings.name = form.own_name.trim().to_string();
                super::join(app, ctx, code);
                app.shared.dialog = Some(shown);
            }
        }
        Some(Asked::ConnectToServer) => app.pending.push(Action::Connect),
        Some(Asked::Positions) => super::positions_dialog(app),
        Some(Asked::Work) => {
            if let Dialog::Positions(form) = &shown {
                work(app, form);
            }
        }
        Some(Asked::Watch) => super::ask(app, Ask::Work { positions: Vec::new(), then: Then::LeaveThem }),
        Some(Asked::Leave) => {
            if let Dialog::Leave(form) = &shown {
                let then = form.to.clone().map_or(Then::LetThemGo, Then::OfferThemTo);
                super::ask(app, Ask::Work { positions: Vec::new(), then });
            }
            super::leave(app);
        }
    }
    ctx.request_repaint();
}

/// The first field takes the keyboard at the first frame; returns whether Enter was pressed in it.
fn text(ui: &mut Ui, name: &str, text: &mut String, hint: &str, takes_focus: bool) -> bool {
    let place = field(ui, name);
    let response = ui.put(place, egui::TextEdit::singleline(text).id_salt(name).hint_text(hint).margin(Margin::symmetric(7, 4)).desired_width(place.width()));
    if takes_focus {
        response.request_focus();
    }
    response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter))
}

#[derive(Clone, Copy, PartialEq)]
enum Mark {
    Good,
    Busy,
    Bad,
}

/// Lines in a frame: what works, what is awaited, what does not.
fn lines(ui: &mut Ui, lines: &[(Mark, String, String)]) {
    egui::Frame::new().fill(egui::Color32::from_rgb(0x1a, 0x1c, 0x20)).stroke(Stroke::new(1.0_f32, theme::BORDER)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (mark, name, note) in lines {
            let (row, _) = draw::row(ui, 24.0, Sense::hover());
            let sign = pos2(row.left() + 15.0, row.center().y);
            match mark {
                Mark::Good => icons::paint(ui, icon!("check"), sign, 13.0, widgets::GOOD),
                Mark::Busy => egui::Spinner::new().color(theme::ACCENT).paint_at(ui, egui::Rect::from_center_size(sign, Vec2::splat(14.0))),
                Mark::Bad => icons::paint(ui, icon!("warning"), sign, 14.0, theme::WARN),
            }
            let note = draw::put(ui, pos2(row.right() - 8.0, row.center().y), Align2::RIGHT_CENTER, draw::cut(ui, note, draw::body(), theme::WEAK, row.width() / 2.0));
            let left = row.left() + 30.0;
            draw::put(ui, pos2(left, row.center().y), Align2::LEFT_CENTER, draw::cut(ui, name, draw::body(), theme::TEXT, note.left() - left - 8.0));
        }
    });
}

fn open(app: &App, ctx: &egui::Context, form: &mut OpenForm) -> Option<Asked> {
    let can_share = app.session.is_some();
    let title = DialogHeader::new(tr!("Work Together"));
    let (asked, x_clicked) = dialog::modal(ctx, "work-together", WIDTH, title, |ui| {
        if !can_share {
            dialog::body(ui, |ui| {
                ui.label(tr!("Follow a mission first: everybody will see the picture that this window makes of it."));
                dialog::hint(ui, tr!("To work in the session of somebody else, you only need their code."));
            });
            return dialog::footer(ui, |ui| {
                let mut asked = dialog::button(ui, tr!("Cancel"), ButtonKind::Plain, true).clicked().then_some(Asked::Close);
                if dialog::button(ui, tr!("Connect to a Server…"), ButtonKind::Primary, true).clicked() {
                    asked = Some(Asked::ConnectToServer);
                }
                asked
            });
        }
        let is_entered = dialog::body(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            let is_new = std::mem::take(&mut form.is_new);
            let is_named = !form.own_name.trim().is_empty();
            let session = text(ui, tr!("Session"), &mut form.name, "", false);
            let own = text(ui, tr!("Your name"), &mut form.own_name, tr!("As the others will read it"), is_new && !is_named);
            dialog::hint(ui, tr!("You get a code to give to your friends. They see the traffic that the radars of their side see, and need neither DCS nor Tacview."));
            session || own
        });
        let is_ready = !form.name.trim().is_empty() && !form.own_name.trim().is_empty();
        dialog::footer(ui, |ui| {
            let mut asked = dialog::button(ui, tr!("Cancel"), ButtonKind::Plain, true).clicked().then_some(Asked::Close);
            if dialog::button(ui, tr!("Open the Session"), ButtonKind::Primary, is_ready).clicked() || is_entered && is_ready {
                asked = Some(Asked::Open);
            }
            asked
        })
    });
    asked.or(x_clicked.then_some(Asked::Close))
}

/// A code in a field, and the button that copies it. Returns whether it was copied.
fn code_row(ui: &mut Ui, name: &str, code: &str) -> bool {
    const BUTTON: f32 = 78.0;
    let place = field(ui, name);
    let shown = place.with_max_x(place.right() - BUTTON - 6.0);
    ui.painter().rect(shown, 2.0, draw::FIELD, Stroke::new(1.0_f32, draw::FIELD_LINE), egui::StrokeKind::Inside);
    draw::put(ui, pos2(shown.left() + 8.0, shown.center().y), Align2::LEFT_CENTER, draw::cut(ui, code, egui::FontId::proportional(12.5), draw::BRIGHT, shown.width() - 12.0));
    let mut line = ui.new_child(egui::UiBuilder::new().max_rect(place.with_min_x(shown.right() + 6.0)).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let copied_id = ui.id().with(("copied", name));
    let was_copied = ui.data(|data| data.get_temp::<f64>(copied_id)).is_some_and(|at| ui.input(|input| input.time) - at < 2.0);
    let clicked = dialog::button(&mut line, if was_copied { tr!("Copied") } else { tr!("Copy") }, if was_copied { ButtonKind::Plain } else { ButtonKind::Primary }, true).clicked();
    if clicked {
        ui.ctx().copy_text(code.to_string());
        let now = ui.input(|input| input.time);
        ui.data_mut(|data| data.insert_temp(copied_id, now));
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(2));
    }
    clicked
}

fn router_lines(hosting: &Hosting) -> (Vec<(Mark, String, String)>, Option<String>) {
    let port = hosting.host.port();
    let open_by_hand = || tr!("Turn UPnP on in the router, or open TCP port {port} by hand to {address}, then type the public address below. A private network such as Tailscale works too.", port = port, address = hosting.local);
    match hosting.router() {
        None => (vec![(Mark::Good, tr!("People of your network can join").to_string(), format!("{}:{port}", hosting.local))], None),
        Some(Router::Asking) => (vec![(Mark::Busy, tr!("Asking the router to open a port").to_string(), "UPnP".into())], None),
        Some(Router::Open(_, outside)) => (vec![(Mark::Good, tr!("Port {port} is open: anybody with the code can join", port = outside), "UPnP".into())], None),
        Some(Router::Silent) => (vec![(Mark::Bad, tr!("The router did not open a port").to_string(), tr!("UPnP does not answer").to_string())], Some(open_by_hand())),
        Some(Router::Refused(reason)) => (vec![(Mark::Bad, tr!("The router did not open a port").to_string(), reason)], Some(open_by_hand())),
        Some(Router::BehindAnother(address)) => {
            let text = tr!("Your provider shares one address between several homes, or a second router stands behind yours: no port can be opened from here. Use a private network such as Tailscale, or let somebody else open the session.");
            (vec![(Mark::Bad, tr!("This connection cannot be reached from outside").to_string(), address.to_string())], Some(text.to_string()))
        }
    }
}

fn codes(app: &mut App, ctx: &egui::Context) -> Option<Asked> {
    let has_position = super::view(app).is_some_and(|shared| shared.own().is_some());
    let is_ready = super::view(app).is_some();
    let is_red = app.session.as_ref().is_some_and(crate::session::Session::side_is_red);
    let Some(hosting) = &mut app.shared.hosting else { return Some(Asked::Close) };
    let (states, help) = router_lines(hosting);
    let is_closed_outside = help.is_some();
    let guests = hosting.host.guest_count().saturating_sub(1);
    let (asked, x_clicked) = dialog::modal(ctx, "codes", CODES_WIDTH, DialogHeader::new(tr!("Work Together")), |ui| {
        dialog::body(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            let mut shown = states;
            let joined = match guests {
                0 => tr!("Nobody joined yet").to_string(),
                1 => tr!("1 person joined").to_string(),
                _ => tr!("{count} people joined", count = guests),
            };
            shown.insert(0, (if is_ready { Mark::Good } else { Mark::Busy }, hosting.name.clone(), joined));
            lines(ui, &shown);
            if let Some(help) = &help {
                ui.label(RichText::new(tr!("For now, only people of your own network can join.")).color(theme::WARN));
                dialog::hint(ui, help.as_str());
                text(ui, tr!("Public address"), &mut hosting.typed_address, tr!("If you opened the port by hand"), false);
            }
            let names = [tr!("Code for blue"), tr!("Code for red")];
            // one's own side first
            for side in if is_red { [1, 0] } else { [0, 1] } {
                debug_assert!(side < SIDES);
                code_row(ui, names[side], &hosting.code(side));
            }
            dialog::hint(ui, tr!("Paste a code to your friends: each opens one side of the same sky. It holds until you close the session."));
        });
        dialog::footer(ui, |ui| {
            let mut asked = None;
            if has_position {
                if dialog::button(ui, tr!("Done"), ButtonKind::Primary, true).clicked() {
                    asked = Some(Asked::Close);
                }
            } else if dialog::button(ui, tr!("Choose a Position…"), ButtonKind::Primary, is_ready).clicked() {
                asked = Some(Asked::Positions);
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                if dialog::button(ui, tr!("Close for Everybody"), ButtonKind::Danger, is_ready).clicked() {
                    asked = Some(Asked::CloseSession);
                }
                if is_closed_outside && dialog::button(ui, tr!("Ask the Router Again"), ButtonKind::Plain, true).clicked() {
                    asked = Some(Asked::AskRouter);
                }
            });
            asked
        })
    });
    asked.or(x_clicked.then_some(Asked::Close))
}

fn join(app: &App, ctx: &egui::Context, form: &mut JoinForm) -> Option<Asked> {
    let is_trying = app.shared.is_joining();
    let typed = form.code.trim();
    let is_code = typed.parse::<Code>().is_ok();
    // told once it is long enough to be one
    let is_wrong = !is_code && typed.chars().filter(char::is_ascii_alphanumeric).count() >= 24;
    let is_in_another = super::view(app).is_some();
    let (asked, x_clicked) = dialog::modal(ctx, "join-session", WIDTH, DialogHeader::new(tr!("Join a Session")), |ui| {
        let is_entered = dialog::body(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            let is_entered = ui.add_enabled_ui(!is_trying, |ui| {
                let is_new = std::mem::take(&mut form.is_new);
                let code = text(ui, tr!("Code"), &mut form.code, "WC-7K3F-9QXM-…", is_new);
                let name = text(ui, tr!("Your name"), &mut form.own_name, tr!("As the others will read it"), false);
                code || name
            });
            match app.shared.failure {
                _ if is_trying => lines(ui, &[(Mark::Busy, tr!("Reaching the host").to_string(), String::new())]),
                _ if is_wrong => _ = ui.label(RichText::new(tr!("A letter of this code is wrong: copy it again.")).color(theme::WARN)),
                Some(problem) => _ = ui.label(RichText::new(problem_text(problem)).color(dialog::ICON_RED)),
                None if is_in_another => _ = dialog::hint(ui, tr!("You leave the session you are in.")),
                None => _ = dialog::hint(ui, tr!("The host gives it to you. Neither DCS nor Tacview is needed on this computer.")),
            }
            is_entered.inner
        });
        let is_ready = is_code && !form.own_name.trim().is_empty() && !is_trying;
        dialog::footer(ui, |ui| {
            let mut asked = dialog::button(ui, tr!("Cancel"), ButtonKind::Plain, true).clicked().then_some(Asked::Close);
            if dialog::button(ui, tr!("Join"), ButtonKind::Primary, is_ready).clicked() || is_entered && is_ready {
                asked = Some(Asked::Join);
            }
            asked
        })
    });
    asked.or(x_clicked.then_some(Asked::Close))
}

fn positions(app: &App, ctx: &egui::Context, form: &mut PositionForm) -> Option<Asked> {
    const ROWS_SHOWN: f32 = 11.0;
    let (Some(session), Some(shared)) = (&app.session, super::view(app)) else { return Some(Asked::Close) };
    let room = &shared.room;
    let has_radio = app.control.srs.is_connected();
    let is_working = shared.own().is_some();
    let (asked, x_clicked) = dialog::modal(ctx, "choose-position", WIDTH, DialogHeader::new(if is_working { tr!("Your Positions") } else { tr!("Choose a Position") }), |ui| {
        dialog::body(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            egui::Frame::new().stroke(Stroke::new(1.0_f32, theme::BORDER)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                egui::ScrollArea::vertical().max_height(24.0 * ROWS_SHOWN).show(ui, |ui| {
                    for position in &room.positions {
                        let holder = room.holder(&position.code);
                        let is_free = holder.is_none_or(|member| member.id == shared.you || member.lost_unix_s.is_some());
                        let place = form.chosen.iter().position(|code| *code == position.code);
                        let note = match holder {
                            Some(member) if member.id == shared.you => tr!("you").to_string(),
                            Some(member) if member.lost_unix_s.is_some() => tr!("{name}, link lost", name = member.name),
                            Some(member) => member.name.clone(),
                            None => tr!("Free").to_string(),
                        };
                        if position_row(ui, position, &note, is_free, place) {
                            match place {
                                Some(place) => _ = form.chosen.remove(place),
                                None => form.chosen.push(position.code.clone()),
                            }
                        }
                    }
                });
            });
            dialog::hint(ui, tr!("Click several to hold them together; the first one is your main one."));
            if dialog::button(ui, tr!("Another One…"), ButtonKind::Plain, form.new_name.is_none()).clicked() {
                form.new_name = Some(String::new());
            }
            if let Some(name) = &mut form.new_name {
                text(ui, tr!("Name"), name, "Nellis SOF", false);
                text(ui, tr!("Its frequency"), form.frequency(room, ""), "251.000", false);
            }
            // several positions, each on its own frequency
            for code in form.chosen.clone() {
                let name = if form.chosen.len() == 1 { tr!("Frequency") } else { room.position_name(&code) };
                text(ui, name, form.frequency(room, &code), "251.000", false);
            }
            // closing one of them, one does not lose its flights without a word
            let (closed, flights) = form.closed(session, shared);
            if let Some(first) = form.chosen.first().filter(|_| flights > 0) {
                let names = closed.iter().map(|code| room.position_name(code)).collect::<Vec<_>>().join(", ");
                let follow = tr!("Move to {position}", position = room.position_name(first));
                let stay = tr!("Leave with {position}, for whoever opens it", position = names);
                let place = field(ui, &tr!("Its flights ({count})", count = flights));
                ui.put(place, |ui: &mut Ui| {
                    egui::ComboBox::from_id_salt("flights-of-closed").width(place.width()).truncate().selected_text(if form.leaves_flights { &stay } else { &follow }).show_ui(ui, |ui| {
                        ui.selectable_value(&mut form.leaves_flights, false, &follow);
                        ui.selectable_value(&mut form.leaves_flights, true, &stay);
                    }).response
                });
            }
            if has_radio {
                ui.checkbox(&mut form.tunes_radio, tr!("Listen and speak on all of them"));
            }
        });
        let is_ready = !form.chosen.is_empty() || form.new_name.as_ref().is_some_and(|name| !name.trim().is_empty());
        dialog::footer(ui, |ui| {
            let mut asked = dialog::button(ui, tr!("Cancel"), ButtonKind::Plain, true).clicked().then_some(Asked::Close);
            if dialog::button(ui, if is_working { tr!("Confirm") } else { tr!("Open the Position") }, ButtonKind::Primary, is_ready).clicked() {
                asked = Some(Asked::Work);
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                if dialog::button(ui, tr!("Only Watch"), ButtonKind::Plain, true).clicked() {
                    asked = Some(Asked::Watch);
                }
            });
            asked
        })
    });
    asked.or(x_clicked.then_some(Asked::Close))
}

/// `place`: among those that are chosen. Returns whether it was clicked.
fn position_row(ui: &mut Ui, position: &Position, note: &str, is_free: bool, place: Option<usize>) -> bool {
    let (rect, response) = draw::row(ui, 24.0, if is_free { Sense::click() } else { Sense::hover() });
    if place.is_some() {
        ui.painter().rect_filled(rect, 0.0, theme::SEL_BG);
    } else if is_free && response.hovered() {
        ui.painter().rect_filled(rect, 0.0, theme::HOVER);
    }
    draw::underline(ui, rect);
    let middle = rect.center().y;
    let color = if !is_free { theme::DISABLED } else if place.is_some() { theme::SEL_TEXT } else { theme::TEXT };
    let font = if place == Some(0) { theme::semibold(12.0) } else { draw::body() };
    draw::put(ui, pos2(rect.left() + 10.0, middle), Align2::LEFT_CENTER, draw::cut(ui, &position.name, font, color, 200.0));
    let frequency = if position.frequency.is_empty() { "---" } else { &position.frequency };
    draw::put(ui, pos2(rect.left() + 230.0, middle), Align2::LEFT_CENTER, draw::figures(ui, frequency, draw::body(), color));
    draw::put(ui, pos2(rect.right() - 10.0, middle), Align2::RIGHT_CENTER, draw::cut(ui, note, draw::body(), if is_free { widgets::GOOD } else { theme::WEAK }, 130.0));
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, is_free, place.is_some(), format!("{} {note}", position.name)));
    response.clicked()
}

/// A code of three letters that nobody has, from a name.
fn code_of(name: &str, taken: &[Position]) -> String {
    let capitals: String = name.split_whitespace().filter_map(|word| word.chars().find(char::is_ascii_alphanumeric)).collect();
    let letters: String = name.chars().filter(char::is_ascii_alphanumeric).collect();
    let base: String = if capitals.len() > 1 { capitals } else { letters }.to_uppercase().chars().take(2).collect();
    let is_free = |code: &String| !code.is_empty() && !taken.iter().any(|position| position.code == *code);
    std::iter::once(base.clone()).chain((2..=9).map(|number| format!("{base}{number}"))).find(is_free).unwrap_or(base)
}

fn work(app: &mut App, form: &PositionForm) {
    let Some(shared) = super::view(app) else { return };
    let typed = |code: &str| form.frequencies.iter().find(|(known, _)| known == code).map(|(_, frequency)| frequency.trim().to_string());
    let mut positions = form.chosen.clone();
    for position in positions.iter().filter_map(|code| shared.room.position(code)) {
        if let Some(frequency) = typed(&position.code).filter(|frequency| *frequency != position.frequency) {
            shared.guest.ask(Ask::Describe(Position { frequency, ..position.clone() }));
        }
    }
    if let Some(name) = form.new_name.as_ref().filter(|name| !name.trim().is_empty()) {
        let code = code_of(name, &shared.room.positions);
        shared.guest.ask(Ask::Describe(Position { code: code.clone(), name: name.trim().to_string(), frequency: typed("").unwrap_or_default(), ..Position::default() }));
        positions.push(code);
    }
    app.shared.leaves_radio = !form.tunes_radio;
    super::work_as(app, positions, if form.leaves_flights { Then::LeaveThem } else { Then::KeepThem });
}

fn leave(app: &App, ctx: &egui::Context, form: &mut LeaveForm) -> Option<Asked> {
    let (Some(session), Some(shared)) = (&app.session, super::view(app)) else { return Some(Asked::Close) };
    let flights = session.contacts.iter().filter(|contact| contact.work.state == picture::ControlState::Assumed).count();
    let is_hosting = app.shared.is_hosting();
    let others = super::next_positions(app, None);
    if !std::mem::replace(&mut form.is_chosen, true) {
        form.to = others.first().cloned();
    }
    let title = if is_hosting { tr!("Close the Session") } else { tr!("Leave the Session") };
    let (asked, x_clicked) = dialog::modal(ctx, "leave-session", 420.0, DialogHeader::new(title), |ui| {
        dialog::body(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            let guests = shared.room.members.len().saturating_sub(1);
            if is_hosting {
                ui.label(if guests == 0 { tr!("Nobody else is there.").to_string() } else { tr!("The others are {count}: they lose the picture at once.", count = guests) });
                dialog::hint(ui, tr!("You keep following the mission alone."));
            } else if flights == 0 {
                ui.label(tr!("You hold no flight."));
            } else {
                ui.label(tr!("You still hold {flights}.", flights = crate::control::aircraft_text(flights)));
                let place = field(ui, tr!("Offer them to"));
                let shown = form.to.as_deref().map_or_else(|| tr!("Nobody: they are free").to_string(), |code| super::who_text(shared, code));
                ui.put(place, |ui: &mut Ui| {
                    egui::ComboBox::from_id_salt("leave-to").width(place.width()).truncate().selected_text(shown).show_ui(ui, |ui| {
                        for code in &others {
                            ui.selectable_value(&mut form.to, Some(code.clone()), super::who_text(shared, code));
                        }
                        ui.selectable_value(&mut form.to, None, tr!("Nobody: they are free"));
                    }).response
                });
            }
        });
        dialog::footer(ui, |ui| {
            let mut asked = dialog::button(ui, tr!("Stay"), ButtonKind::Plain, true).clicked().then_some(Asked::Close);
            let (name, kind) = if is_hosting { (tr!("Close for Everybody"), ButtonKind::Danger) } else { (tr!("Leave"), ButtonKind::Primary) };
            if dialog::button(ui, name, kind, true).clicked() {
                asked = Some(Asked::Leave);
            }
            asked
        })
    });
    asked.or(x_clicked.then_some(Asked::Close))
}

fn ended(ctx: &egui::Context, problem: Problem) -> Option<Asked> {
    let (asked, x_clicked) = dialog::modal(ctx, "session-ended", 400.0, DialogHeader::new(tr!("The Session Is Over")), |ui| {
        dialog::body(ui, |ui| ui.label(problem_text(problem)));
        dialog::footer(ui, |ui| dialog::button(ui, tr!("Close"), ButtonKind::Primary, true).clicked().then_some(Asked::Close))
    });
    asked.or(x_clicked.then_some(Asked::Close))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_position_gets_letters_of_its_own() {
        let taken = |codes: &[&str]| -> Vec<Position> { codes.iter().map(|code| Position { code: code.to_string(), ..Position::default() }).collect() };
        assert_eq!((code_of("Nellis SOF", &[]), code_of("Bandsaw", &[]), code_of("Nellis SOF", &taken(&["NS", "NS2"]))), ("NS".into(), "BA".into(), "NS3".into()));
    }
}
