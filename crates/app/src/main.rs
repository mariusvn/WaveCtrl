// Release builds are a Windows GUI program: no console window opens with them (debug builds keep theirs).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod action;
mod airspace;
mod app;
mod approach;
mod bars;
mod charts;
mod connect;
mod control;
mod coverage;
mod dcs_ground;
mod dcs_pavement;
mod dcs_ranges;
mod debrief;
mod fonts;
mod french;
mod inspector;
mod labels;
mod latest;
mod missing;
mod mode;
mod panels;
#[cfg(test)]
mod played;
mod player;
mod practice;
mod plugins;
mod preferences;
mod raw_video;
mod saved_session;
mod scope_area;
mod serve;
mod session;
mod shared;
mod theatres;
mod title_bar;
mod views;
mod welcome;
mod widgets;
mod work;

use std::collections::HashMap;
use std::path::PathBuf;
use ui::startup;

/// From the `VERSION` file at the root of the repository (bumped at each release).
const VERSION: &str = include_str!("../../../VERSION").trim_ascii();

#[derive(Default)]
pub struct Args {
    /// The recording to open.
    recording: Option<PathBuf>,
    /// Seconds after its start to show it at, paused (visual checks).
    at_s: Option<f64>,
    /// Draw the window, save a PNG of it and quit (visual checks).
    screenshot: Option<PathBuf>,
    /// A server to join: "10.0.0.2" or "10.0.0.2:42674".
    connect: Option<String>,
    /// Synthetic input (see `ui::automation`).
    script: Option<String>,
    /// Actions to run at start (names of keymap.txt).
    exec: Vec<String>,
    size: Option<[f32; 2]>,
    language: Option<i18n::Language>,
    /// A file of local procedures, instead of the one of the preferences.
    procedures: Option<PathBuf>,
    /// Files of lines, with those of the preferences.
    maps: Vec<PathBuf>,
    /// The folder of DCS, instead of looking for it; one that does not exist shows what is seen without DCS.
    dcs: Option<PathBuf>,
    /// Plugins being written: on from the start, read again when their files change.
    plugins: Vec<PathBuf>,
    /// The code of a session to join.
    join: Option<String>,
    /// As the others read it.
    name: Option<String>,
    /// Codes of the positions to hold there, for checks: "BJ" or "NT,NG".
    position: Vec<String>,
    /// Without any window: a server that shares a mission.
    serve: Option<serve::Orders>,
}

const USAGE: &str = "usage: wavectrl [recording.acmi] [--connect host[:port]] [--procedures file.ron] [--map file.geojson]... [--dcs folder] [--plugin file.wasm]... [--at seconds] [--lang en|fr] [--size WxH] [--screenshot out.png] [--script \"click 10 10; key F11\"] [--exec Action,Action]\n       wavectrl --join CODE [--name name] [--position BJ,CR]\n       wavectrl --serve [--connect host[:port]] [--red] [--name name] [--port 10320] [--tacview-password word] [--router]";

fn parse_args(mut words: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut args = Args::default();
    while let Some(word) = words.next() {
        let mut value = || words.next().ok_or(format!("{word}: value expected"));
        match word.as_str() {
            "--at" => args.at_s = Some(value()?.parse().ok().filter(|seconds: &f64| seconds.is_finite() && *seconds >= 0.0).ok_or("--at 300")?),
            "--screenshot" => args.screenshot = Some(value()?.into()),
            "--script" => args.script = Some(value()?),
            "--connect" => args.connect = Some(value()?),
            "--join" => args.join = Some(value()?),
            "--name" => args.name = Some(value()?),
            "--position" => args.position = value()?.split(',').map(str::to_uppercase).collect(),
            "--serve" => _ = args.serve.get_or_insert_default(),
            "--port" => args.serve.get_or_insert_default().port = value()?.parse().map_err(|_| "--port 10320")?,
            "--tacview-password" => args.serve.get_or_insert_default().password = value()?,
            "--red" => args.serve.get_or_insert_default().is_red = true,
            "--router" => args.serve.get_or_insert_default().asks_router = true,
            "--procedures" => args.procedures = Some(value()?.into()),
            "--plugin" => args.plugins.push(value()?.into()),
            "--dcs" => args.dcs = Some(value()?.into()),
            "--map" => args.maps.push(value()?.into()),
            "--exec" => args.exec = value()?.split(',').map(str::to_string).collect(),
            "--lang" => args.language = Some(i18n::Language::from_code(&value()?).ok_or("--lang en|fr")?),
            "--size" => {
                let size = value()?;
                let (width, height) = size.split_once('x').ok_or("--size 1600x960")?;
                args.size = Some([width.parse().map_err(|_| "--size: bad width")?, height.parse().map_err(|_| "--size: bad height")?]);
            }
            option if option.starts_with('-') => return Err(format!("unknown option {option}")),
            _ if args.recording.is_some() => return Err("only one recording".into()),
            _ => args.recording = Some(word.into()),
        }
    }
    Ok(args)
}

/// "fr_FR.UTF-8", "fr-CA" or "fr": the language alone. Windows gives a number instead.
#[cfg(any(not(windows), test))]
fn language_of_locale(locale: &str) -> Option<i18n::Language> {
    i18n::Language::from_code(&locale.split(['_', '-', '.', '@']).next()?.to_lowercase())
}

/// None: it could not be read, or it is none of ours.
fn language_of_system() -> Option<i18n::Language> {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            safe fn GetUserDefaultUILanguage() -> u16;
        }
        // the ten lower bits are the language, the others the country
        const FRENCH: u16 = 0x0c;
        (GetUserDefaultUILanguage() & 0x3ff == FRENCH).then_some(i18n::Language::French)
    }
    #[cfg(target_os = "macos")]
    {
        // a program that is not started from a terminal has no LANG there. The line after the bracket: `    "fr-FR",`
        let output = std::process::Command::new("defaults").args(["read", "-g", "AppleLanguages"]).output().ok()?;
        let list = String::from_utf8_lossy(&output.stdout).into_owned();
        language_of_locale(list.lines().nth(1)?.trim().trim_matches(['"', ',']))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        // the first that is set decides, as for any program
        let locale = ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().filter_map(|name| std::env::var(name).ok()).find(|locale| !locale.is_empty())?;
        language_of_locale(&locale)
    }
}

fn main() -> std::process::ExitCode {
    // started from a terminal: print there; started from the Start menu: nothing to attach to
    #[cfg(all(windows, not(debug_assertions)))]
    // SAFETY: plain Win32 call without pointers
    unsafe {
        windows_sys::Win32::System::Console::AttachConsole(windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS);
    }
    env_logger::init();
    osm::set_program(osm::Program { name: "wavectrl", version: VERSION, description: "Air traffic control for DCS and other simulators" });
    i18n::add_french(french::CATALOGS);
    let args = parse_args(std::env::args().skip(1)).unwrap_or_else(|e| {
        eprintln!("wavectrl: {e}\n{USAGE}");
        std::process::exit(2);
    });
    if args.serve.is_some() {
        return serve::run(args);
    }
    let automated = args.screenshot.is_some() || args.script.is_some();
    let settings: HashMap<String, String> = if automated { Default::default() } else { startup::saved_settings() };
    let saved_language = settings.get("language").and_then(|code| i18n::Language::from_code(code));
    // before any text is drawn, the native loading card included; the first call wins
    // at the first start, that of the system; a check must not depend on it
    let of_system = || if automated { None } else { language_of_system() };
    i18n::set_language(args.language.or(saved_language).or_else(of_system).unwrap_or_default());
    // eframe multiplies it by the size of the interface
    let interface_size = settings.get("preferences").map_or(100, |setting| preferences::Preferences::from_setting(setting).interface_size);
    let least_window_divisor = (interface_size as f32 / 100.0).max(1.0);
    let window = startup::MainWindow {
        icon: include_bytes!("../../../assets/wavectrl-256.png"),
        logo: title_bar::LOGO,
        size: args.size.unwrap_or([1600.0, 960.0]),
        // a screen of 1920 by 1080 pixels at 200 % has 540 points, less the task bar
        min_size: [960.0, 480.0].map(|points| points / least_window_divisor),
        splash: !automated,
        automated,
    };
    let mut options = startup::options(window, &settings);
    options.viewport = options.viewport.with_decorations(!title_bar::IS_OURS);
    match eframe::run_native("wavectrl", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, args))))) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("wavectrl: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_language_of_the_system_is_read() {
        use i18n::Language::{English, French};
        assert_eq!(["fr_FR.UTF-8", "fr-CA", "fr", "en_GB", "C.UTF-8", "de_DE@euro"].map(language_of_locale), [Some(French), Some(French), Some(French), Some(English), None, None]);
    }

    #[test]
    fn reads_the_command_line() {
        let parse = |line: &str| parse_args(line.split_whitespace().map(str::to_string));
        let args = parse("a.acmi --at 300 --size 1600x960 --lang fr --exec ShowDebrief,HidePanels --map one.geojson --map two.geojson").unwrap();
        assert_eq!((args.at_s, args.size, args.language, args.exec.len(), args.maps.len()), (Some(300.0), Some([1600.0, 960.0]), Some(i18n::Language::French), 2, 2));
        let guest = parse("--join WC-1 --name iris --position ke,na").unwrap();
        assert_eq!((guest.join.as_deref(), guest.name.as_deref(), guest.position), (Some("WC-1"), Some("iris"), vec!["KE".to_string(), "NA".into()]));
        let server = parse("--serve --connect 10.0.0.2 --port 4000 --router").unwrap().serve.unwrap();
        assert!(server.port == 4000 && server.asks_router && !server.is_red);
        for wrong in ["--port x", "--join", "--size 1600", "--lang xx", "--screenshot", "a.acmi b.acmi", "--word", "--at -1", "--at NaN"] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
    }
}
