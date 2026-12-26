//! The link against a small server of ours, which answers as a real one was seen to.

use opus_pure::{Application, OpusEncoder};
use srs::{Channel, Coalition, Heard, Options, Problem, Radio, Step, Transponder, Tuning};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

const PILOT: &str = r#"{"ClientGuid":"PILOTPILOTPILOTPILOT00","Name":"Viper","Coalition":2,"Seat":0,"RadioInfo":{"unit":"F-16C_50","unitId":16781824,"iff":{"mode3":4201,"mode4":true,"status":1},"radios":[]}}"#;

struct Server {
    udp: UdpSocket,
    port: u16,
    /// What the client says, line by line.
    lines: Receiver<String>,
    tcp: Receiver<TcpStream>,
}

/// Answers to the introduction, and gives blue to the password "eagle".
fn server() -> Server {
    // both protocols on one port, as SRS
    let (listener, udp) = (0..50)
        .find_map(|_| {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let udp = UdpSocket::bind(listener.local_addr().unwrap()).ok()?;
            Some((listener, udp))
        })
        .unwrap();
    let port = udp.local_addr().unwrap().port();
    let (line_sender, lines) = channel();
    let (tcp_sender, tcp) = channel();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        tcp_sender.send(stream.try_clone().unwrap()).unwrap();
        for line in BufReader::new(stream.try_clone().unwrap()).lines().map_while(Result::ok) {
            let answer = if line.contains(r#""MsgType":2"#) {
                format!(r#"{{"MsgType":2,"Clients":[{PILOT}],"ServerSettings":{{"SHOW_TRANSMITTER_NAME":"True"}},"Version":"2.5.0.0"}}"#)
            } else if line.contains(r#""MsgType":7"#) {
                format!(r#"{{"MsgType":7,"Client":{{"Coalition":{}}},"Version":"2.5.0.0"}}"#, if line.contains("eagle") { 2 } else { 0 })
            } else {
                String::new()
            };
            if !answer.is_empty() {
                stream.write_all((answer + "\n").as_bytes()).unwrap();
            }
            let _ = line_sender.send(line);
        }
    });
    Server { udp, port, lines, tcp }
}

fn tuned(text: &str) -> Channel {
    Channel { tuning: Tuning::parse(text).unwrap(), is_listening: true, is_transmitting: true, volume: 1.0 }
}

fn join(server: &Server, password: &str) -> Radio {
    let options = Options { address: "127.0.0.1".into(), port: server.port, password: password.into(), name: "Tower".into(), sound: Default::default() };
    Radio::connect(options, vec![tuned("251"), tuned("124 AM")], || {})
}

fn wait_until(what: &str, is_so: impl Fn() -> bool) {
    let start = Instant::now();
    while !is_so() {
        assert!(start.elapsed() < Duration::from_secs(10), "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// As the pilot sends it, laid out by hand: 251 MHz AM.
fn voice(number: u64) -> Vec<u8> {
    let mut encoder = OpusEncoder::new(16_000, 1, Application::Voip).unwrap();
    let mut audio = [0; 1500];
    let length = encoder.encode(&[0.0; 640], 640, &mut audio).unwrap();
    let mut bytes = Vec::new();
    for part in [length + 10 + 63, length, 10] {
        bytes.extend((part as u16).to_le_bytes());
    }
    bytes.extend(&audio[..length]);
    bytes.extend(251e6f64.to_le_bytes());
    bytes.extend([0, 0]);
    bytes.extend(16_781_824u32.to_le_bytes());
    bytes.extend(number.to_le_bytes());
    bytes.push(0);
    bytes.extend(b"PILOTPILOTPILOTPILOT00PILOTPILOTPILOTPILOT00");
    bytes
}

#[test]
fn one_joins_a_side_and_hears_who_speaks_until_they_stop() {
    let server = server();
    let radio = join(&server, "eagle");
    wait_until("joined", || radio.status().step == Step::Joined(Coalition::Blue));
    assert!(radio.status().shows_names);
    let pilots = radio.pilots();
    assert_eq!((pilots.len(), pilots[0].name.as_str(), pilots[0].unit_id, pilots[0].transponder, pilots[0].is_speaking), (1, "Viper", 16_781_824, Some(Transponder { squawk: Some(4201) }), false));

    // the ping says where to send voices
    let mut ping = [0; 64];
    let (length, client) = server.udp.recv_from(&mut ping).unwrap();
    assert_eq!(length, 22);
    let [guard, tower] = ["251", "124"].map(|text| Tuning::parse(text).unwrap());
    assert_eq!(radio.heard(&guard), Heard::Quiet(None));
    (1..4).for_each(|number| _ = server.udp.send_to(&voice(number), client).unwrap());
    wait_until("heard", || matches!(radio.heard(&guard), Heard::Voice(pilot) if pilot.name == "Viper"));
    assert_eq!(radio.heard(&tower), Heard::Quiet(None));
    assert!(radio.pilots()[0].is_speaking);
    // damaged ones change nothing
    server.udp.send_to(&[255; 100], client).unwrap();
    wait_until("quiet again", || matches!(radio.heard(&guard), Heard::Quiet(Some(_))));
}

#[test]
fn the_side_is_repeated_and_new_frequencies_are_told() {
    let server = server();
    let radio = join(&server, "eagle");
    let next_with = |part: &str| loop {
        let line = server.lines.recv_timeout(Duration::from_secs(10)).unwrap();
        if line.contains(part) {
            return line;
        }
    };
    let update = next_with(r#""MsgType":3"#);
    assert!(update.contains(r#""Coalition":2"#) && update.contains("251000000") && update.contains("124000000"), "{update}");
    radio.tune(vec![tuned("30.5 FM")]);
    let update = next_with(r#""MsgType":3"#);
    assert!(update.contains("30500000") && !update.contains("251000000") && update.contains(r#""Coalition":2"#), "{update}");
}

#[test]
fn each_failure_has_its_reason() {
    let refused = server();
    let radio = join(&refused, "wrong");
    wait_until("refused", || radio.status().step == Step::Ended(Problem::Refused));

    let cut = server();
    let radio = join(&cut, "");
    wait_until("joined on nobody's side", || radio.status().step == Step::Joined(Coalition::None));
    cut.tcp.recv().unwrap().shutdown(std::net::Shutdown::Both).unwrap();
    wait_until("cut", || radio.status().step == Step::Ended(Problem::Cut));
    assert!(radio.pilots().is_empty());

    // something that hangs up without a word
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let options = Options { address: "127.0.0.1".into(), port: listener.local_addr().unwrap().port(), password: String::new(), name: "Tower".into(), sound: Default::default() };
    let radio = Radio::connect(options, Vec::new(), || {});
    drop(listener.accept().unwrap());
    wait_until("not SRS", || radio.status().step == Step::Ended(Problem::NotSrs));
}
