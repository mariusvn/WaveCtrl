//! One plugin and its thread: reads the file, turns it on and off, gives it events, and stops it when it fails.

use crate::network::Answer;
use crate::sandbox::{self, State, subject_out};
use crate::{About, Event, Fault, Gesture, LONGEST_MS, Letter, MOST_WAITING_LETTERS, Permission, Pointer, Published, Refusal, Shown, Snapshot, Status};
use picture::Order;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};
use wasmtime::component::{Component, HasSelf, Linker};
use wasmtime::{Config, Engine, Store, Trap};

pub enum Message {
    /// There is a new snapshot. Sent once however many come: a late plugin only reads the newest.
    Picture,
    Event(Event),
    Letter(Letter),
    /// The mouse moved, a tool in hand: as `Picture`.
    Pointed,
    Turn { is_on: bool },
    /// Reads the file again.
    Reload,
    Answer { run: u32, id: String, answer: Result<Answer, String> },
    Quit,
}

/// A plugin of the user. Dropped, it stops.
pub struct Plugin {
    pub path: PathBuf,
    messages: Sender<Message>,
    snapshot: Arc<Mutex<Arc<Snapshot>>>,
    is_picture_waiting: Arc<AtomicBool>,
    /// The newest move of the mouse that it has not been told yet.
    move_waiting: Arc<Mutex<Option<Event>>>,
    published: Arc<Mutex<Published>>,
    /// Given and not taken by the program yet.
    gestures: Arc<Mutex<Vec<Gesture>>>,
    /// Sent and not carried yet.
    letters: Arc<Mutex<Vec<Letter>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Plugin {
    /// Reads what the file says of itself, and leaves it off. `store`: the file where it may keep its settings, if it may. `repaint` is
    /// called when there is something new to show.
    pub fn open(path: &Path, store: Option<PathBuf>, repaint: impl Fn() + Send + 'static) -> Plugin {
        let (messages, received) = channel();
        let plugin = Plugin { path: path.to_path_buf(), messages: messages.clone(), snapshot: Arc::default(), is_picture_waiting: Arc::default(), move_waiting: Arc::default(), published: Arc::default(), gestures: Arc::default(), letters: Arc::default() };
        let runner = Runner {
            path: path.to_path_buf(),
            store_path: store,
            messages,
            snapshot: plugin.snapshot.clone(),
            is_picture_waiting: plugin.is_picture_waiting.clone(),
            move_waiting: plugin.move_waiting.clone(),
            published: plugin.published.clone(),
            gestures: plugin.gestures.clone(),
            letters: plugin.letters.clone(),
            repaint: Box::new(repaint),
            component: None,
            running: None,
            is_wanted: false,
            run: 0,
            next_tick: Instant::now(),
        };
        std::thread::Builder::new().name("plugin".into()).spawn(move || runner.live(&received)).expect("a thread can be started");
        plugin
    }

    pub fn turn(&self, is_on: bool) {
        self.send(Message::Turn { is_on });
    }

    /// The file was written again.
    pub fn reload(&self) {
        self.send(Message::Reload);
    }

    /// What the controller sees now. Never waits.
    pub fn see(&self, snapshot: Arc<Snapshot>) {
        *lock(&self.snapshot) = snapshot;
        if !self.is_picture_waiting.swap(true, Ordering::AcqRel) {
            self.send(Message::Picture);
        }
    }

    /// `snapshot`: what is seen from now on, without a word about it: the event comes first.
    pub fn tell(&self, event: Event, snapshot: Arc<Snapshot>) {
        *lock(&self.snapshot) = snapshot;
        self.send(Message::Event(event));
    }

    /// As `tell`, for a mouse that moves more often than a plugin may answer.
    pub fn point(&self, id: String, pointer: Pointer, snapshot: Arc<Snapshot>) {
        *lock(&self.snapshot) = snapshot;
        if lock(&self.move_waiting).replace(Event::ToolMoved { id, pointer }).is_none() {
            self.send(Message::Pointed);
        }
    }

    /// What it gave since the last time, the oldest first.
    pub fn take_gestures(&self) -> Vec<Gesture> {
        std::mem::take(&mut lock(&self.gestures))
    }

    pub(crate) fn take_letters(&self) -> Vec<Letter> {
        std::mem::take(&mut lock(&self.letters))
    }

    /// Of another plugin.
    pub(crate) fn hear(&self, letter: Letter) {
        self.send(Message::Letter(letter));
    }

    pub fn published(&self) -> Published {
        lock(&self.published).clone()
    }

    /// Without a copy.
    pub fn read<T>(&self, read: impl FnOnce(&Published) -> T) -> T {
        read(&lock(&self.published))
    }

    fn send(&self, message: Message) {
        // a thread that is gone published why
        let _ = self.messages.send(message);
    }
}

impl Drop for Plugin {
    fn drop(&mut self) {
        self.send(Message::Quit);
    }
}

struct Running {
    store: Store<State>,
    exported: sandbox::Plugin,
}

struct Runner {
    path: PathBuf,
    store_path: Option<PathBuf>,
    messages: Sender<Message>,
    snapshot: Arc<Mutex<Arc<Snapshot>>>,
    is_picture_waiting: Arc<AtomicBool>,
    move_waiting: Arc<Mutex<Option<Event>>>,
    published: Arc<Mutex<Published>>,
    gestures: Arc<Mutex<Vec<Gesture>>>,
    letters: Arc<Mutex<Vec<Letter>>>,
    repaint: Box<dyn Fn() + Send>,
    component: Option<(Component, About)>,
    running: Option<Running>,
    /// The user turned it on.
    is_wanted: bool,
    /// Counts the runs: an answer for a former one is lost.
    run: u32,
    /// A plugin has something to do while nothing happens: a clock, a page to read again.
    next_tick: Instant,
}

const BETWEEN_TICKS: Duration = Duration::from_secs(1);

impl Runner {
    fn live(mut self, received: &Receiver<Message>) {
        self.load();
        loop {
            let message = if self.running.is_some() {
                match received.recv_timeout(self.next_tick.saturating_duration_since(Instant::now())) {
                    Ok(message) => message,
                    Err(RecvTimeoutError::Timeout) => {
                        self.next_tick = Instant::now() + BETWEEN_TICKS;
                        self.give("tick", String::new(), None, String::new());
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            } else {
                let Ok(message) = received.recv() else { return };
                message
            };
            match message {
                Message::Quit => return,
                Message::Turn { is_on } => {
                    self.is_wanted = is_on;
                    self.stop();
                    if is_on {
                        self.start();
                    }
                }
                Message::Reload => {
                    self.stop();
                    self.load();
                    if self.is_wanted {
                        self.start();
                    }
                }
                Message::Picture => {
                    // before it is read: one that comes meanwhile is told again
                    self.is_picture_waiting.store(false, Ordering::Release);
                    self.give("picture-changed", String::new(), None, String::new());
                }
                Message::Event(event) => self.tell(event),
                Message::Letter(Letter { topic, text }) => self.give("message", topic, None, text),
                Message::Pointed => {
                    let moved = lock(&self.move_waiting).take();
                    moved.into_iter().for_each(|event| self.tell(event));
                }
                Message::Answer { run, id, answer } => {
                    if let Some(running) = self.running.as_mut().filter(|_| run == self.run) {
                        running.store.data_mut().receive(&id, answer);
                        self.give("answered", id, None, String::new());
                    }
                }
            }
        }
    }

    fn publish(&self, change: impl FnOnce(&mut Published)) {
        change(&mut lock(&self.published));
        (self.repaint)();
    }

    /// Reads the file, and what it says of itself.
    fn load(&mut self) {
        self.publish(|published| published.status = Status::Loading);
        match read(&self.path, self.messages.clone()) {
            Ok((component, about)) => {
                self.component = Some((component, about.clone()));
                self.publish(|published| *published = Published { about: Some(about), status: Status::Off, ..Published::default() });
            }
            Err(refusal) => {
                self.component = None;
                self.publish(|published| *published = Published { status: Status::Refused(refusal), ..Published::default() });
            }
        }
    }

    fn start(&mut self) {
        let Some((component, about)) = &self.component else { return };
        self.run += 1;
        let stored = self.store_path.as_ref().and_then(|path| std::fs::read(path).ok()).and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        let state = State::new(lock(&self.snapshot).clone(), &about.id, &about.permissions, stored, self.messages.clone(), self.run);
        match instantiate(component, state) {
            Ok((store, exported)) => {
                self.running = Some(Running { store, exported });
                self.publish(|published| (published.status, published.longest_ms, published.run) = (Status::Running, 0.0, self.run));
                self.call(|exported, store| exported.call_start(store));
            }
            Err(e) => self.publish(|published| published.status = Status::Stopped(Fault::Failed(e.root_cause().to_string()))),
        }
    }

    fn stop(&mut self) {
        self.running = None;
        // it is off: nothing more is given in its name
        lock(&self.gestures).clear();
        lock(&self.letters).clear();
        self.publish(|published| {
            published.shown = Shown::default();
            published.revision += 1;
            // a refused file stays refused
            if matches!(published.status, Status::Running | Status::Stopped(_)) {
                published.status = Status::Off;
            }
        });
    }

    fn tell(&mut self, event: Event) {
        let nothing = String::new;
        match event {
            Event::Jumped => self.give("jumped", nothing(), None, nothing()),
            Event::SessionOpened => self.give("session-opened", nothing(), None, nothing()),
            Event::SessionClosed => self.give("session-closed", nothing(), None, nothing()),
            Event::Selected(subject) => self.give("selected", nothing(), subject, nothing()),
            Event::Clicked(id) => self.give("clicked", id, None, nothing()),
            Event::Changed { id, value } => self.give("changed", id, None, value),
            Event::ToolStarted(id) => self.give("tool-started", id, None, nothing()),
            Event::ToolMoved { id, pointer } => self.give_at("tool-moved", id, pointer.contact, Some(pointer.place), nothing()),
            Event::ToolClicked { id, pointer, is_secondary } => self.give_at("tool-clicked", id, pointer.contact, Some(pointer.place), if is_secondary { "secondary".into() } else { nothing() }),
            Event::ToolEnded(id) => self.give("tool-ended", id, None, nothing()),
            Event::OrderGiven { about, order } => {
                if let Some((kind, value)) = words_of(&order) {
                    self.give("order-given", kind.into(), Some(about), value);
                }
            }
            Event::Command { word, about, rest } => self.give("command", word, about, rest),
        }
    }

    fn give(&mut self, kind: &str, id: String, subject: Option<picture::Subject>, value: String) {
        self.give_at(kind, id, subject, None, value);
    }

    fn give_at(&mut self, kind: &str, id: String, subject: Option<picture::Subject>, place: Option<picture::Flat>, value: String) {
        let event = sandbox::wavectrl::plugin::types::Event { kind: kind.into(), id, subject: subject.as_ref().map(subject_out), place: place.map(sandbox::place), value };
        self.call(|exported, store| exported.call_handle(store, &event));
    }

    /// Lets the plugin work, within its time, then shows what it made; or stops it.
    fn call(&mut self, work: impl FnOnce(&sandbox::Plugin, &mut Store<State>) -> wasmtime::Result<()>) {
        let snapshot = lock(&self.snapshot).clone();
        let Some(running) = &mut self.running else { return };
        running.store.data_mut().snapshot = snapshot;
        let start = Instant::now();
        let result = within_time(&mut running.store, |store| work(&running.exported, store));
        let took_ms = start.elapsed().as_secs_f32() * 1000.0;
        let state = running.store.data_mut();
        let (shown, log) = (state.shown.clone(), state.log.clone());
        if std::mem::take(&mut state.is_stored_changed) && let Some(path) = &self.store_path {
            keep(path, &state.stored);
        }
        let (gestures, letters) = (std::mem::take(&mut state.gestures), std::mem::take(&mut state.letters));
        let fault = result.err().map(|error| fault_of(&error, state.last_words.take()));
        let gives = fault.is_none() && !(gestures.is_empty() && letters.is_empty());
        if fault.is_some() {
            self.running = None;
        } else {
            lock(&self.gestures).extend(gestures);
            let mut waiting = lock(&self.letters);
            let room = MOST_WAITING_LETTERS.saturating_sub(waiting.len());
            waiting.extend(letters.into_iter().take(room));
        }
        let is_new = {
            let mut published = lock(&self.published);
            let is_shown_new = fault.is_some() || published.shown != shown;
            published.revision += u64::from(is_shown_new);
            let is_new = is_shown_new || gives || published.log != log;
            // forgets slowly the longest one
            published.longest_ms = took_ms.max(published.longest_ms * 0.98);
            published.log = log;
            match fault {
                Some(fault) => {
                    published.shown = Shown::default();
                    published.status = Status::Stopped(fault);
                }
                None => published.shown = shown,
            }
            is_new
        };
        if is_new {
            (self.repaint)();
        }
    }
}

/// As the contract names the orders; none for those that it does not.
fn words_of(order: &Order) -> Option<(&'static str, String)> {
    let written = |number: &Option<u16>| number.map(|number| number.to_string()).unwrap_or_default();
    Some(match order {
        Order::Assume => ("assume", String::new()),
        Order::Release => ("release", String::new()),
        Order::Transfer(sector) => ("transfer", sector.clone()),
        Order::Level(level) => ("level", level.to_string()),
        Order::Heading(heading) => ("heading", written(heading)),
        Order::Speed(speed) => ("speed", written(speed)),
        Order::Direct(point) => ("direct", point.clone()),
        Order::ExitLevel(level) => ("exit-level", level.to_string()),
        Order::Note(text) => ("note", text.clone()),
        _ => return None,
    })
}

fn fault_of(error: &wasmtime::Error, last_words: Option<String>) -> Fault {
    if let Some(words) = last_words {
        return Fault::Failed(words);
    }
    if error.downcast_ref::<Trap>() == Some(&Trap::Interrupt) {
        return Fault::TooSlow;
    }
    let cause = error.root_cause().to_string();
    if cause.contains("growing memory") { Fault::TooMuchMemory } else { Fault::Failed(cause) }
}

/// Another program may read it meanwhile: it is never seen half written.
fn keep(path: &Path, stored: &BTreeMap<String, String>) {
    let written = path.with_extension("new");
    let folder = path.parent().map(std::fs::create_dir_all);
    if matches!(folder, None | Some(Ok(()))) && std::fs::write(&written, serde_json::to_vec(stored).unwrap_or_default()).is_ok() {
        // what a plugin keeps is no loss for the radar
        let _ = std::fs::rename(written, path);
    }
}

fn read(path: &Path, messages: Sender<Message>) -> Result<(Component, About), Refusal> {
    let bytes = std::fs::read(path).map_err(|e| Refusal::Unreadable(e.to_string()))?;
    let not_a_plugin = |e: String| Refusal::NotAPlugin(e);
    // what `cargo build` makes is a module; the tools of others make components
    const COMPONENT: &[u8] = b"\0asm\x0d\0\x01\0";
    let bytes = if bytes.starts_with(COMPONENT) {
        bytes
    } else {
        let encoded = wit_component::ComponentEncoder::default().validate(true).module(&bytes).and_then(|encoder| encoder.encode());
        encoded.map_err(|e| not_a_plugin(e.root_cause().to_string()))?
    };
    let component = Component::from_binary(engine(), &bytes).map_err(|e| not_a_plugin(e.root_cause().to_string()))?;
    // it sees nothing and may do nothing yet
    let state = State::new(Arc::default(), "", &[], BTreeMap::new(), messages, 0);
    let (mut store, exported) = instantiate(&component, state).map_err(|e| Refusal::NeedsNewer(e.root_cause().to_string()))?;
    let mut said = None;
    within_time(&mut store, |store| {
        said = Some(exported.call_describe(store)?);
        Ok(())
    })
    .map_err(|e| not_a_plugin(e.root_cause().to_string()))?;
    let said = said.ok_or_else(|| not_a_plugin("it says nothing".into()))?;
    let mut permissions = Vec::new();
    for word in said.permissions {
        permissions.push(Permission::read(&word).ok_or(Refusal::NeedsNewer(word))?);
    }
    let [id, name, version, author, summary] = [said.id, said.name, said.version, said.author, said.summary].map(sandbox::short);
    Ok((component, About { id, name, version, author, summary, permissions }))
}

fn instantiate(component: &Component, state: State) -> wasmtime::Result<(Store<State>, sandbox::Plugin)> {
    let mut linker = Linker::new(engine());
    sandbox::Plugin::add_to_linker::<_, HasSelf<_>>(&mut linker, |state: &mut State| state)?;
    let mut store = Store::new(engine(), state);
    store.limiter(|state| &mut state.limits);
    let mut exported = None;
    within_time(&mut store, |store| {
        exported = Some(sandbox::Plugin::instantiate(store, component, &linker)?);
        Ok(())
    })?;
    Ok((store, exported.expect("it was made a line above")))
}

// ---------------- time ----------------

const TICK: Duration = Duration::from_millis(10);

/// How many plugins work now: the clock below sleeps when there are none.
static WORKING: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

fn engine() -> &'static Engine {
    static ENGINE: OnceLock<Engine> = OnceLock::new();
    ENGINE.get_or_init(|| {
        let mut config = Config::new();
        config.epoch_interruption(true);
        let engine = Engine::new(&config).expect("this processor is supported");
        let clock = engine.clone();
        std::thread::Builder::new()
            .name("plugin-clock".into())
            .spawn(move || {
                loop {
                    let mut working = lock(&WORKING.0);
                    while *working == 0 {
                        working = WORKING.1.wait(working).unwrap_or_else(PoisonError::into_inner);
                    }
                    drop(working);
                    std::thread::sleep(TICK);
                    clock.increment_epoch();
                }
            })
            .expect("a thread can be started");
        engine
    })
}

fn within_time(store: &mut Store<State>, work: impl FnOnce(&mut Store<State>) -> wasmtime::Result<()>) -> wasmtime::Result<()> {
    store.set_epoch_deadline(LONGEST_MS / TICK.as_millis() as u64);
    *lock(&WORKING.0) += 1;
    WORKING.1.notify_all();
    let result = work(store);
    *lock(&WORKING.0) -= 1;
    result
}
