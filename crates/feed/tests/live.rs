//! The client against a fake host, over real connections of this computer.

#[path = "../examples/fake_tacview/server.rs"]
mod server;

use feed::live::handshake::password_hashes;
use feed::live::{Client, End, Problem, Status, Step};
use server::Server;
use std::io::Write;
use std::net::TcpListener;
use std::sync::mpsc::TryRecvError;
use std::time::{Duration, Instant};
use world::{ObjectId, Recording};

const SAMPLE: &str = include_str!("../../../samples/senaki.acmi");

fn until<T>(what: &str, mut look: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(found) = look() {
            return found;
        }
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn join(server: &Server, password: &str) -> Client {
    let guest_count = server.guests().len();
    let client = Client::connect("127.0.0.1", server.address.port(), password);
    until("the host sees the client", || (server.guests().len() > guest_count).then_some(()));
    client
}

/// Takes what comes until the mission is known to that second.
fn follow(client: &Client, recording: &mut Recording, newest_s: f64) {
    until("the mission goes on", || {
        let batch = client.try_next().ok()?;
        recording.add(batch.piece);
        (batch.newest_s >= newest_s).then_some(())
    });
}

fn end_of(client: &Client) -> End {
    until("the client gives up", || match client.status().step {
        Step::Ended(end) => Some(end),
        _ => None,
    })
}

#[test]
fn a_mission_followed_from_its_start_is_the_recording() {
    let server = Server::start(0, SAMPLE, &[]).unwrap();
    let client = join(&server, "");
    until("the client waits for the first frame", || (client.status().step == Step::Waiting).then_some(()));
    assert!(matches!(client.try_next(), Err(TryRecvError::Empty)));
    let mut recording = Recording::default();
    for time_s in [2.0, 100.0, server.ends_s()] {
        server.play_until(time_s);
        follow(&client, &mut recording, time_s);
    }
    assert_eq!(client.status(), Status { step: Step::Live, host_name: "Fake Tacview".into() });
    assert_eq!(server.guests(), [("WaveCtrl".to_string(), "0".to_string())]);
    assert!(client.silence() < Duration::from_secs(20));
    assert!(recording == feed::parse(SAMPLE.as_bytes()).unwrap().recording);
}

#[test]
fn passwords_open_or_do_not() {
    let hashes = password_hashes("Sésame 7");
    // a host of today, and one that only knows the former hash
    for accepted in &hashes {
        let server = Server::start(0, SAMPLE, std::slice::from_ref(accepted)).unwrap();
        server.play_until(10.0);
        let client = join(&server, "Sésame 7");
        // second 0 is the moment one comes in
        follow(&client, &mut Recording::default(), 0.0);
        assert_eq!(server.guests().last().map(|(_, hash)| hash), Some(accepted));
        assert_eq!(end_of(&join(&server, "sesame")), End::Failed(Problem::PasswordRefused));
        assert_eq!(end_of(&join(&server, "")), End::Failed(Problem::PasswordNeeded));
    }
}

#[test]
fn after_a_cut_the_mission_is_taken_up_again() {
    let server = Server::start(0, SAMPLE, &[]).unwrap();
    let client = join(&server, "");
    server.play_until(100.0);
    let mut recording = Recording::default();
    follow(&client, &mut recording, 100.0);
    let before = recording.clone();
    server.cut();
    let problem = until("the cut is noticed", || match client.status().step {
        Step::Lost { problem, attempt } => Some((problem, attempt)),
        _ => None,
    });
    assert_eq!(problem, (Problem::Cut, 1));
    server.play_until(160.0);
    follow(&client, &mut recording, 160.0);
    server.play_until(170.0);
    follow(&client, &mut recording, 170.0);
    assert_eq!(client.status().step, Step::Live);
    // nobody is there twice, and what came before is kept
    assert_eq!(recording.objects.len(), before.objects.len());
    let enfield = recording.object(ObjectId(0x101)).unwrap();
    let known = &before.object(ObjectId(0x101)).unwrap().samples;
    assert!(enfield.samples.starts_with(known) && enfield.samples.len() > known.len() + 5 && enfield.removed_s.is_none());
}

#[test]
fn what_is_not_a_host_is_named() {
    let answering = |greeting: &'static [u8]| {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let _ = socket.write_all(greeting);
            // the client hangs up first, or the test ends
            std::thread::sleep(Duration::from_secs(30));
        });
        end_of(&Client::connect("127.0.0.1", port, ""))
    };
    assert_eq!(answering(b"HTTP/1.1 400 Bad Request\r\n\r\n\0"), End::Failed(Problem::NotTacview));
    assert_eq!(answering(b"XtraLib.Stream.0\nTacview.RealTimeTelemetry.3\nHost\n\0"), End::Failed(Problem::OtherVersion("3".into())));
    assert_eq!(answering(b"XtraLib.Stream.0\nTacview.RealTimeTelemetry.0\nHost\n\0\x01\x02\nmore\n"), End::Failed(Problem::NotTacview));
    let free_port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    assert_eq!(end_of(&Client::connect("127.0.0.1", free_port, "")), End::Failed(Problem::NothingListens));
}
