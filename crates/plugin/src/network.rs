//! What a plugin may ask of the network: HTTPS, to the hosts that its user accepted, and no other. A redirection is followed when it leads
//! to one of them.

use std::fmt;
use std::time::Duration;

const LONGEST: Duration = Duration::from_secs(20);
const MOST_ANSWER_BYTES: u64 = 4 << 20;
const MOST_REQUEST_BYTES: usize = 1 << 20;
const MOST_REDIRECTIONS: usize = 5;

/// "example.org", "*.example.org" for all those under it, or "*" for anywhere.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Host(String);

impl Host {
    pub fn read(text: &str) -> Option<Host> {
        let name = text.strip_prefix("*.").unwrap_or(text);
        // "*.org" would be half of the world
        let is_wide = name != text && !name.contains('.');
        let is_name = !is_wide && !name.is_empty() && name.len() <= 253 && name.split('.').all(|part| !part.is_empty() && part.chars().all(|letter| letter.is_ascii_alphanumeric() || letter == '-'));
        (text == "*" || is_name).then(|| Host(text.to_ascii_lowercase()))
    }

    pub fn is_anywhere(&self) -> bool {
        self.0 == "*"
    }

    fn allows(&self, host: &str) -> bool {
        let host = host.to_ascii_lowercase();
        let is_under = |parent: &str| host.strip_suffix(parent).is_some_and(|before| before.len() > 1 && before.ends_with('.'));
        self.is_anywhere() || self.0 == host || self.0.strip_prefix("*.").is_some_and(is_under)
    }

    /// This computer: a program of the user's that listens there has no certificate.
    fn is_this_computer(host: &str) -> bool {
        host == "localhost" || host == "127.0.0.1"
    }
}

impl fmt::Display for Host {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

pub struct Request {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

pub struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
}

/// Why this request may not go, told to the author of the plugin.
pub fn refusal(request: &Request, allowed: &[Host]) -> Option<String> {
    let Ok(uri) = request.url.parse::<ureq::http::Uri>() else { return Some("this address cannot be read".into()) };
    let host = uri.host().unwrap_or_default();
    if !allowed.iter().any(|one| one.allows(host)) {
        return Some(format!("the permission network:{host} is missing"));
    }
    match uri.scheme_str() {
        Some("https") => {}
        // named, not reached through "*": what listens on this computer trusts it
        Some("http") if Host::is_this_computer(host) && allowed.iter().any(|one| !one.is_anywhere() && one.allows(host)) => {}
        _ => return Some("only https addresses".into()),
    }
    (request.body.len() > MOST_REQUEST_BYTES).then(|| "the request is too large".into())
}

/// Waits for the answer: on a thread of its own. The request was allowed already; where it is sent on is checked here.
pub fn send(mut request: Request, allowed: &[Host]) -> Result<Answer, String> {
    for _ in 0..MOST_REDIRECTIONS {
        let (answer, location) = send_once(&request)?;
        let Some(location) = location.filter(|_| (300..400).contains(&answer.status)) else { return Ok(answer) };
        request.url = joined(&request.url, &location);
        // as browsers do, but for 307 and 308, which ask for the same again
        if !matches!(answer.status, 307 | 308) {
            request.method = "GET".into();
            request.body.clear();
        }
        // what it said to the first host is not for the next one
        request.headers.clear();
        if let Some(refusal) = refusal(&request, allowed) {
            return Err(format!("sent on to {}: {refusal}", request.url));
        }
    }
    Err("sent on too many times".into())
}

/// Where a redirection leads from an address: another address, or a path of the same host.
fn joined(from: &str, location: &str) -> String {
    let Some(path) = location.strip_prefix('/').filter(|path| !path.starts_with('/')) else { return location.to_string() };
    let host_end = from.find("://").map_or(0, |scheme| from[scheme + 3..].find('/').map_or(from.len(), |slash| scheme + 3 + slash));
    format!("{}/{path}", &from[..host_end])
}

fn send_once(request: &Request) -> Result<(Answer, Option<String>), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(LONGEST)).max_redirects(0).max_redirects_will_error(false).http_status_as_error(false).user_agent("WaveCtrl-plugin").build().into();
    let mut builder = ureq::http::Request::builder().method(request.method.as_str()).uri(&request.url);
    for (name, value) in &request.headers {
        builder = builder.header(name, value);
    }
    let sent = if request.body.is_empty() { agent.run(builder.body(()).map_err(|e| e.to_string())?) } else { agent.run(builder.body(request.body.as_slice()).map_err(|e| e.to_string())?) };
    let mut response = sent.map_err(|e| e.to_string())?;
    let location = response.headers().get("location").and_then(|location| location.to_str().ok()).map(str::to_string);
    let body = response.body_mut().with_config().limit(MOST_ANSWER_BYTES).read_to_vec().map_err(|e| e.to_string())?;
    Ok((Answer { status: response.status().as_u16(), body }, location))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plugin_only_reaches_the_hosts_it_named() {
        let refused = |url: &str, allowed: &[&str]| {
            let allowed: Vec<Host> = allowed.iter().map(|host| Host::read(host).unwrap()).collect();
            refusal(&Request { method: "GET".into(), url: url.into(), headers: Vec::new(), body: Vec::new() }, &allowed).is_some()
        };
        assert!(!refused("https://example.org/a?b", &["example.org"]) && !refused("https://Example.org:8443/", &["example.org"]) && !refused("https://anywhere.net", &["*"]));
        for url in ["https://evil.org/", "https://example.org.evil.org/", "https://example.org@evil.org/", "https://sub.example.org/", "http://example.org/", "file:///c:/", "example.org", ""] {
            assert!(refused(url, &["example.org"]), "{url}");
        }
        assert!(!refused("http://localhost:3000/", &["localhost"]) && refused("http://localhost:3000/", &["*"]) && refused("https://example.org/", &[]));
    }

    #[test]
    fn all_the_hosts_under_a_name_can_be_allowed() {
        let google = Host::read("*.googleusercontent.com").unwrap();
        assert!(google.allows("doc-0s-sheets.googleusercontent.com") && google.allows("A.B.GoogleUserContent.com"));
        assert!(["googleusercontent.com", ".googleusercontent.com", "evilgoogleusercontent.com", "googleusercontent.com.evil.org"].iter().all(|host| !google.allows(host)));
    }

    #[test]
    fn a_redirection_leads_to_an_address_or_to_a_path() {
        assert_eq!(joined("https://a.org/b/c?d", "/e"), "https://a.org/e");
        assert_eq!(joined("https://a.org", "/e"), "https://a.org/e");
        assert_eq!([joined("https://a.org/b", "https://f.org/g"), joined("https://a.org/b", "//f.org/g")], ["https://f.org/g", "//f.org/g"]);
    }

    #[test]
    fn a_host_is_a_name_and_nothing_else() {
        assert!(["example.org", "a-b.c", "localhost", "127.0.0.1", "*", "*.example.org"].iter().all(|text| Host::read(text).is_some()));
        assert!(["", "a b", "*.org", "a/b", "a:80", "a..b", "é.fr"].iter().all(|text| Host::read(text).is_none()));
    }
}
