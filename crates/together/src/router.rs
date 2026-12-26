//! The port of the router, opened by the program itself (UPnP) for as long as the session lasts.

use igd_next::{AddPortError, PortMappingProtocol, SearchOptions, search_gateway};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// The router closes the port by itself after this: a program that stops badly leaves nothing open. Some routers only open for ever, until
/// they are told: then only a program that stops badly leaves its port, and it takes it back the next time.
const LENT_FOR: Duration = Duration::from_secs(3600);
const NAME: &str = "WaveCtrl";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Router {
    Asking,
    /// Its address seen from outside, and the port there.
    Open(Ipv4Addr, u16),
    /// No router answers: UPnP is off, or it does not have it.
    Silent,
    /// It answers, and does not open the port: in its own words.
    Refused(String),
    /// Its own address is not a public one: another router stands before the Internet, or the provider shares one address between homes.
    BehindAnother(Ipv4Addr),
}

/// Closes the port when it is dropped.
pub struct OpenPort {
    state: Arc<Mutex<Router>>,
    is_wanted: Sender<()>,
    thread: std::thread::JoinHandle<()>,
}

impl OpenPort {
    /// Same as to drop it, but waits until the router closed the port, not longer than this.
    pub fn close(self, within: Duration) {
        drop(self.is_wanted);
        let limit = std::time::Instant::now() + within;
        while !self.thread.is_finished() && std::time::Instant::now() < limit {
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn state(&self) -> Router {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

/// That of this computer on its own network. Nothing is sent.
pub fn own_address() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    // any address of the Internet: only the way to it is looked for
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(address) if !address.is_unspecified() => Some(address),
        _ => None,
    }
}

fn is_public(address: Ipv4Addr) -> bool {
    let [first, second, ..] = address.octets();
    let is_shared = first == 100 && (64..128).contains(&second);
    !(address.is_private() || address.is_loopback() || address.is_link_local() || address.is_unspecified() || is_shared)
}

/// Asks at once, on a thread of its own. `changed` is called when the router answered.
pub fn open_port(port: u16, changed: impl Fn() + Send + 'static) -> OpenPort {
    let state = Arc::new(Mutex::new(Router::Asking));
    let (is_wanted, left) = channel();
    let told = state.clone();
    let thread = std::thread::spawn(move || {
        let tell = |router: Router| {
            *told.lock().unwrap_or_else(PoisonError::into_inner) = router;
            changed();
        };
        keep_open(port, &left, tell);
    });
    OpenPort { state, is_wanted, thread }
}

fn keep_open(port: u16, left: &Receiver<()>, tell: impl Fn(Router)) {
    let Some(local) = own_address() else { return tell(Router::Silent) };
    let mut search = SearchOptions::default();
    search.timeout = Some(Duration::from_secs(4));
    let Ok(gateway) = search_gateway(search) else { return tell(Router::Silent) };
    let public = match gateway.get_external_ip() {
        Ok(IpAddr::V4(public)) => public,
        Ok(IpAddr::V6(_)) => return tell(Router::Silent),
        Err(error) => return tell(Router::Refused(error.to_string())),
    };
    if !is_public(public) {
        return tell(Router::BehindAnother(public));
    }
    let here = SocketAddr::from((local, port));
    let mut seconds = LENT_FOR.as_secs() as u32;
    let mut asked = gateway.add_port(PortMappingProtocol::TCP, port, here, seconds, NAME);
    if matches!(asked, Err(AddPortError::OnlyPermanentLeasesSupported)) {
        seconds = 0;
        asked = gateway.add_port(PortMappingProtocol::TCP, port, here, seconds, NAME);
    }
    let outside = match asked {
        Ok(()) => port,
        // somebody else has it: any other one will do
        Err(_) => match gateway.add_any_port(PortMappingProtocol::TCP, here, seconds, NAME) {
            Ok(outside) => outside,
            Err(error) => return tell(Router::Refused(error.to_string())),
        },
    };
    tell(Router::Open(public, outside));
    // until nobody holds `OpenPort` any more
    while left.recv_timeout(LENT_FOR / 2) == Err(RecvTimeoutError::Timeout) {
        let _ = gateway.add_port(PortMappingProtocol::TCP, outside, here, seconds, NAME);
    }
    let _ = gateway.remove_port(PortMappingProtocol::TCP, outside);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_shared_by_several_homes_are_not_public() {
        let public = |text: &str| is_public(text.parse().unwrap());
        assert!(public("82.65.12.200") && public("100.128.0.1"));
        assert!(["192.168.1.1", "10.0.0.1", "172.20.0.1", "100.64.3.2", "100.127.0.1", "127.0.0.1", "169.254.1.1", "0.0.0.0"].iter().all(|text| !public(text)));
    }
}
