//! Real links on this computer: one host, several guests, and a network that cuts.

use picture::{Area, Order, Picture, Position, Subject, Track};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddrV4, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use together::{Ask, Guest, Host, Introduction, Link, Member, Mission, Problem, Refusal, Room, Snapshot, Then, To};

const CODES: [&str; 12] = ["KE", "KW", "BJ", "CR", "NT", "NG", "NC", "NA", "ST", "DM", "GC", "XX"];

fn room() -> Room {
    let position = |code: &&str| Position { code: code.to_string(), name: code.to_string(), ..Position::default() };
    let area = Area { name: "R-61A".into(), holder: "BJ".into(), owner: "BJ".into(), limits: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]], ..Area::default() };
    Room { positions: CODES.iter().map(position).collect(), areas: vec![area], ..Room::default() }
}

fn mission(title: &str) -> Mission {
    Mission { title: title.into(), start_unix_s: 1000, ..Mission::default() }
}

fn snapshot(time_s: f64) -> Snapshot {
    let tracks = (1..=20).map(|number| Track { number, ..Track::default() }).collect();
    Snapshot { picture: Picture { time_s, tracks, ..Picture::default() }, ..Snapshot::default() }
}

fn host() -> Host {
    let host = Host::open("Trial", 0, None, None).unwrap();
    host.begin(0, mission("Trial"), Some(room()));
    host.show(0, snapshot(1.0));
    host
}

fn join_at(port: u16, key: [u8; 3], token: u64, name: &str) -> Guest {
    Guest::join(Introduction { addresses: vec![SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)], key, token, name: name.into() }, || {})
}

fn join(host: &Host, token: u64, name: &str) -> Guest {
    let guest = join_at(host.port(), host.key(0), token, name);
    until("joined", || guest.link() == Link::Joined);
    guest
}

fn until(what: &str, mut is_so: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !is_so() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn work(codes: &[&str]) -> Ask {
    Ask::Work { positions: codes.iter().map(|code| code.to_string()).collect(), then: Then::KeepThem }
}

fn order(track: u32, order: Order) -> Ask {
    Ask::Orders { subject: Subject::Track(track), orders: vec![order], anyway: false }
}

/// Between a guest and the host: it can be cut, and it is slow.
struct Cable {
    port: u16,
    links: Arc<Mutex<Vec<TcpStream>>>,
    is_cut: Arc<AtomicBool>,
}

impl Cable {
    fn to(host: u16, delay: Duration) -> Cable {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let cable = Cable { port: listener.local_addr().unwrap().port(), links: Arc::default(), is_cut: Arc::default() };
        let (links, is_cut) = (cable.links.clone(), cable.is_cut.clone());
        std::thread::spawn(move || {
            for near in listener.incoming().flatten() {
                if is_cut.load(Ordering::Relaxed) {
                    continue;
                }
                let far = TcpStream::connect((Ipv4Addr::LOCALHOST, host)).unwrap();
                links.lock().unwrap().extend([near.try_clone().unwrap(), far.try_clone().unwrap()]);
                for (mut from, mut to) in [(near.try_clone().unwrap(), far.try_clone().unwrap()), (far, near)] {
                    std::thread::spawn(move || {
                        let mut bytes = [0; 4096];
                        while let Ok(length @ 1..) = from.read(&mut bytes) {
                            std::thread::sleep(delay);
                            if to.write_all(&bytes[..length]).is_err() {
                                break;
                            }
                        }
                        let _ = to.shutdown(Shutdown::Both);
                    });
                }
            }
        });
        cable
    }

    fn cut(&self, is_cut: bool) {
        self.is_cut.store(is_cut, Ordering::Relaxed);
        if is_cut {
            self.links.lock().unwrap().drain(..).for_each(|link| _ = link.shutdown(Shutdown::Both));
        }
    }
}

#[test]
fn a_flight_goes_from_one_window_to_another() {
    let host = host();
    let (control, range) = (join(&host, 1, "iris"), join(&host, 2, "marius"));
    control.ask(work(&["KE"]));
    range.ask(work(&["BJ"]));
    until("both work", || control.room().1.members.iter().filter(|member| !member.positions.is_empty()).count() == 2);
    // of two who want the same position, one is told
    control.ask(work(&["KE", "BJ"]));
    until("told", || control.take_refusals() == [Refusal::PositionTaken("marius".into())]);
    control.ask(order(7, Order::Assume));
    control.ask(order(7, Order::Transfer("BJ".into())));
    until("offered", || range.room().1.steps.len() == 2);
    range.ask(order(7, Order::Assume));
    let holder = |guest: &Guest| {
        let ((_, room), (_, snapshot)) = (guest.room(), guest.snapshot());
        let contacts = room.contacts_for(guest.you(), &snapshot.unwrap().picture, &[], &room.board());
        contacts[6].work.handover.holder.clone()
    };
    until("accepted", || holder(&control).as_deref() == Some("BJ"));
    assert_eq!(holder(&range).as_deref(), Some("BJ"));
    // a message for one is not even sent to the others
    let tower = join(&host, 3, "jules");
    control.ask(Ask::Say { to: To::Position("BJ".into()), about: None, text: "Range hot?".into() });
    until("read", || range.room().1.messages.len() == 1);
    control.ask(Ask::Say { to: To::Everybody, about: None, text: "Hello".into() });
    until("read by all", || tower.room().1.messages.len() == 1);
    assert_eq!((tower.room().1.messages[0].text.as_str(), range.room().1.messages.len()), ("Hello", 2));
    // nor given to who comes later
    let late = join(&host, 4, "tomas");
    assert_eq!(late.room().1.messages.len(), 1);
}

#[test]
fn voices_go_where_they_are_spoken_to() {
    let host = host();
    let guests = [join(&host, 1, "iris"), join(&host, 2, "marius"), join(&host, 3, "jules")];
    guests[1].ask(work(&["BJ"]));
    until("works", || guests[0].room().1.holder("BJ").is_some());
    let voices = guests.each_ref().map(|guest| guest.take_voices().unwrap());
    assert!(guests[0].take_voices().is_none());
    guests[0].mouth().say(To::Position("BJ".into()), 1, vec![1, 2, 3]);
    guests[0].mouth().say(To::Everybody, 2, vec![4]);
    let soon = Duration::from_secs(5);
    let first = voices[1].recv_timeout(soon).unwrap();
    assert_eq!((first.audio, first.is_for_all, first.from), (vec![1, 2, 3], false, guests[0].you()));
    assert_eq!(voices[1].recv_timeout(soon).unwrap().number, 2);
    assert_eq!(voices[2].recv_timeout(soon).unwrap().number, 2);
    // not to oneself
    assert!(voices[0].try_recv().is_err());
}

#[test]
fn who_drops_finds_their_place_again() {
    let host = host();
    let cable = Cable::to(host.port(), Duration::ZERO);
    let watcher = join(&host, 1, "iris");
    let guest = join_at(cable.port, host.key(0), 2, "marius");
    until("joined", || guest.link() == Link::Joined);
    guest.ask(work(&["BJ"]));
    guest.ask(order(7, Order::Assume));
    let of = |name: &str| -> Option<Member> { watcher.room().1.members.iter().find(|member| member.name == name).cloned() };
    until("works", || of("marius").is_some_and(|member| !member.positions.is_empty()) && watcher.room().1.steps.len() == 1);
    cable.cut(true);
    until("seen as lost", || of("marius").is_some_and(|member| member.lost_unix_s.is_some()));
    until("knows it", || matches!(guest.link(), Link::Lost { .. }));
    // what one asks meanwhile waits
    guest.ask(order(7, Order::Level(220)));
    cable.cut(false);
    until("back", || guest.link() == Link::Joined && of("marius").is_some_and(|member| member.lost_unix_s.is_none()));
    until("done", || watcher.room().1.steps.len() == 2);
    assert_eq!((of("marius").unwrap().positions, watcher.room().1.members.len()), (vec!["BJ".to_string()], 2));
    // leaving is another thing: the place is free at once
    drop(guest);
    until("gone", || of("marius").is_none());
}

#[test]
fn one_is_told_why_one_does_not_come_in() {
    let host = host();
    let ended = |port, key| {
        let guest = join_at(port, key, 9, "nobody");
        until("ended", || matches!(guest.link(), Link::Ended(_)));
        guest.link()
    };
    assert_eq!(ended(host.port(), [1, 1, 1]), Link::Ended(Problem::WrongKey));
    // something else that listens
    let other = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = other.local_addr().unwrap().port();
    std::thread::spawn(move || other.incoming().flatten().for_each(|mut stream| _ = stream.write_all(b"HTTP/1.1 400 Bad Request\r\n")));
    assert_eq!(ended(port, host.key(0)), Link::Ended(Problem::NotWaveCtrl));
    let guest = join(&host, 1, "iris");
    // the red side is not there: whoever makes the pictures is told that it is wanted
    let red = join_at(host.port(), host.key(1), 5, "ivan");
    let mut is_wanted = false;
    until("wanted", || {
        is_wanted |= host.wanted().sides[1];
        is_wanted
    });
    assert_eq!(red.link(), Link::Reaching);
    host.begin(1, Mission { is_red: true, ..mission("Trial") }, Some(room()));
    until("in", || red.link() == Link::Joined);
    // sides know nothing of each other
    assert!(red.room().1.members.len() == 1 && guest.room().1.members.len() == 1);
    drop(host);
    until("closed", || guest.link() == Link::Ended(Problem::Closed));
}

#[test]
fn a_session_outlives_its_host_and_its_mission() {
    let folder = std::env::temp_dir().join(format!("wavectrl-together-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let open = |port| {
        let host = Host::open("Trial", port, None, Some(folder.clone())).unwrap();
        host.begin(0, mission("Trial"), Some(room()));
        host.show(0, snapshot(1.0));
        host
    };
    let first = open(0);
    let keys = [first.key(0), first.key(1)];
    let guest = join(&first, 2, "marius");
    guest.ask(work(&["BJ"]));
    guest.ask(order(7, Order::Assume));
    let on_flight = Ask::Orders { subject: Subject::Callsign("HOG11".into()), orders: vec![Order::Level(150)], anyway: false };
    guest.ask(on_flight);
    guest.ask(Ask::Say { to: To::Everybody, about: None, text: "Hello".into() });
    until("said", || guest.room().1.messages.len() == 1);
    let file = folder.join("together-blue.bin");
    until("kept", || file.exists());
    std::thread::sleep(Duration::from_millis(100));
    // as after a crash: the file stays
    let identity = folder.join("together-host.bin");
    let (kept, kept_identity) = (std::fs::read(&file).unwrap(), std::fs::read(&identity).unwrap());
    drop(first);
    until("erased when closed", || !file.exists());
    std::fs::write(&file, kept).unwrap();
    std::fs::write(&identity, kept_identity).unwrap();
    // the codes that were given still open it
    let second = open(0);
    assert_eq!([second.key(0), second.key(1)], keys);
    let again = join(&second, 2, "marius");
    let room = again.room().1;
    assert_eq!((room.member(again.you()).unwrap().positions.as_slice(), room.messages.len()), (["BJ".to_string()].as_slice(), 1));
    // the numbers of the tracks are others now, the callsigns are not
    let subjects: Vec<Subject> = room.board().all().iter().map(|command| command.subject.clone()).collect();
    assert!(!subjects.is_empty() && subjects.iter().all(|subject| *subject == Subject::Callsign("HOG11".into())));

    // another mission: people and messages stay
    let number = again.mission().0;
    second.begin(0, mission("The next one"), Some(room_without_plans()));
    until("another mission", || again.mission().0 != number);
    let room = again.room().1;
    assert!(room.steps.is_empty() && room.messages.len() == 1 && room.member(again.you()).unwrap().positions == ["BJ"]);
    drop(second);
    let _ = std::fs::remove_dir_all(&folder);
}

fn room_without_plans() -> Room {
    room()
}

/// Twelve people press everything, over slow links that are cut: at the end, all have the same room, and it holds together.
#[test]
fn all_rooms_are_the_same_whatever_happens() {
    let host = host();
    let is_over = Arc::new(AtomicBool::new(false));
    let refused = Arc::new(AtomicU32::new(0));
    let people: Vec<_> = (0..12_u64)
        .map(|person| {
            let cable = Cable::to(host.port(), Duration::from_millis(person * 3));
            let guest = Arc::new(join_at(cable.port, host.key(0), 100 + person, &format!("person{person}")));
            let (hands, is_over, refused) = (guest.clone(), is_over.clone(), refused.clone());
            let thread = std::thread::spawn(move || {
                let mut state = person.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
                let mut roll = |among: u64| {
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    state % among
                };
                until("joined", || hands.link() == Link::Joined);
                hands.ask(work(&[CODES[person as usize]]));
                while !is_over.load(Ordering::Relaxed) {
                    let track = 1 + roll(20) as u32;
                    let other = CODES[roll(12) as usize].to_string();
                    let ask = match roll(14) {
                        0 | 1 => order(track, Order::Assume),
                        2 | 3 => order(track, Order::Transfer(other)),
                        4 => order(track, Order::Level(roll(40) as u16 * 10)),
                        5 => order(track, Order::Release),
                        6 => order(track, Order::RefuseOffer { by: String::new(), word: "no".into() }),
                        7 => order(track, Order::PointOut { by: String::new(), to: other }),
                        8 => order(track, Order::RequestOf { by: String::new(), to: other, order: Box::new(Order::Level(100)) }),
                        9 => order(track, Order::AcceptRequest),
                        10 => Ask::Undo,
                        11 => Ask::Say { to: To::Everybody, about: None, text: format!("{track}") },
                        12 => Ask::Work { positions: vec![other], then: Then::OfferThemTo("KE".into()) },
                        _ => work(&[CODES[person as usize]]),
                    };
                    hands.ask(ask);
                    if roll(120) == 0 {
                        cable.cut(true);
                        std::thread::sleep(Duration::from_millis(roll(300)));
                        cable.cut(false);
                    }
                    std::thread::sleep(Duration::from_millis(1 + roll(8)));
                }
                refused.fetch_add(hands.take_refusals().len() as u32, Ordering::Relaxed);
                cable
            });
            (guest, thread)
        })
        .collect();
    for second in 0..60 {
        host.show(0, snapshot(second as f64));
        std::thread::sleep(Duration::from_millis(100));
    }
    is_over.store(true, Ordering::Relaxed);
    let people: Vec<_> = people.into_iter().map(|(guest, thread)| (guest, thread.join().unwrap())).collect();
    until("everybody is back", || people.iter().all(|(guest, _)| guest.link() == Link::Joined));
    // the last word of each is heard, then nothing moves any more
    let mut last = 0;
    until("quiet", || {
        std::thread::sleep(Duration::from_millis(700));
        let number: u64 = people.iter().map(|(guest, _)| guest.room().0).sum();
        std::mem::replace(&mut last, number) == number
    });
    let rooms: Vec<Arc<Room>> = people.iter().map(|(guest, _)| guest.room().1).collect();
    assert!(rooms[0].steps.len() > 200 && refused.load(Ordering::Relaxed) > 50, "{} steps, {} refused", rooms[0].steps.len(), refused.load(Ordering::Relaxed));
    for room in &rooms[1..] {
        assert_eq!(room.steps, rooms[0].steps);
        assert_eq!((&room.members, &room.areas, &room.messages), (&rooms[0].members, &rooms[0].areas, &rooms[0].messages));
    }
    // no position has two people
    for code in CODES {
        assert!(rooms[0].members.iter().filter(|member| member.positions.contains(&code.to_string())).count() <= 1, "{code}");
    }
}
