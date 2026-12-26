//! `wavectrl --serve`: the host without a window, for the computer of the DCS server or any other that stays on. It follows what the Tacview
//! of DCS says, one mission after another, and writes the codes of the two sides, which stay the same from one evening to the next.

use crate::connect;
use crate::session::{self, Session};
use crate::shared::hosting::{Hosting, Wishes};
use crate::{Args, control};
use picture::{Chart, Procedures};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;
use together::{Router, SIDES};

#[derive(Default)]
pub struct Orders {
    /// 0: the usual one.
    pub port: u16,
    /// Of Tacview's telemetry.
    pub password: String,
    /// The side whose picture is made first; the other one is made when somebody of it comes.
    pub is_red: bool,
    /// Asks the router for a port, as the window does.
    pub asks_router: bool,
}

const LOOK_EVERY: Duration = Duration::from_millis(500);

/// The keys of the codes, kept so that a code holds for ever.
fn keys(folder: &PathBuf) -> [[u8; 3]; SIDES] {
    let file = folder.join("keys");
    if let Some(known) = std::fs::read(&file).ok().filter(|bytes| bytes.len() == 6) {
        return [[known[0], known[1], known[2]], [known[3], known[4], known[5]]];
    }
    let drawn = together::random().to_le_bytes();
    let _ = std::fs::create_dir_all(folder);
    let _ = std::fs::write(file, &drawn[..6]);
    [[drawn[0], drawn[1], drawn[2]], [drawn[3], drawn[4], drawn[5]]]
}

pub fn run(args: Args) -> ExitCode {
    let Orders { port, password, is_red, asks_router } = args.serve.unwrap_or_default();
    let chart = Arc::new(ron::from_str::<Chart>(include_str!("../data/georgia.ron")).expect("the chart is tested").from_nautical());
    control::dcs_towers::look_in(args.dcs);
    let procedures = match args.procedures.map(|path| std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|text| Procedures::read(&text))).transpose() {
        Ok(procedures) => procedures,
        Err(error) => {
            eprintln!("wavectrl: --procedures: {error}");
            return ExitCode::from(2);
        }
    };
    let address = args.connect.unwrap_or_else(|| "127.0.0.1".into());
    let Some(source) = connect::source_at(&address, &password, is_red) else {
        eprintln!("wavectrl: --connect {address}: not an address");
        return ExitCode::from(2);
    };
    // a recording instead of a mission: to try it
    let session: Option<Session> = match &args.recording {
        Some(path) => match session::open(path, &chart) {
            Ok(opened) => {
                let session = Session::new(opened, args.at_s.unwrap_or(0.0), || {});
                session.player.play(true);
                Some(session)
            }
            Err(error) => {
                eprintln!("wavectrl: {error}");
                return ExitCode::from(2);
            }
        },
        None => {
            println!("Waiting for the mission of {address}…");
            connect::follow_again(&source, &chart, || true)
        }
    };
    let Some(session) = session else { return ExitCode::FAILURE };
    let is_recording = args.recording.is_some();
    let folder = eframe::storage_dir(osm::program().name).unwrap_or_else(std::env::temp_dir).join("server");
    let name = args.name.unwrap_or_else(|| session.title.clone());
    let wishes = Wishes { name: name.clone(), port, keys: Some(keys(&folder)), folder: Some(folder.clone()).filter(|_| !is_recording), asks_router };
    let hosting = match Hosting::open(session, wishes, chart, procedures, Some(source).filter(|_| !is_recording), || {}) {
        Ok(hosting) => hosting,
        Err((_, error)) => {
            eprintln!("wavectrl: {error}");
            return ExitCode::FAILURE;
        }
    };
    println!("{name}: listening on port {}", hosting.host.port());
    let mut told = None;
    let mut last_guests = 0;
    loop {
        let router = hosting.router();
        // the address of the router comes a moment later, and the codes with it
        if router != Some(Router::Asking) && told.as_ref() != Some(&router) {
            match &router {
                Some(Router::Open(public, port)) => println!("Open to the Internet at {public}, port {port}"),
                Some(problem) => println!("The router did not open the port: {problem:?}"),
                None => println!("Network of {} alone, or a port that you open yourself (--router asks the router)", hosting.local),
            }
            let codes = format!("Blue  {}\nRed   {}", hosting.code(0), hosting.code(1));
            println!("{codes}");
            // started by a shortcut or with the computer, nobody reads what it prints
            let file = folder.join("codes.txt");
            if std::fs::write(&file, codes + "\n").is_ok() {
                println!("They are kept in {}", file.display());
            }
            told = Some(router);
        }
        let guests = hosting.host.guest_count();
        if guests != last_guests {
            last_guests = guests;
            println!("{guests} controllers");
        }
        std::thread::sleep(LOOK_EVERY);
    }
}
