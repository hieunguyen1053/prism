//! Outbound connections never follow redirects with credentials.
//! OAuth callbacks are accepted only once, on a dedicated loopback listener.
use anyhow::{Context, Result, bail, ensure};
use base64::Engine;
use reqwest::blocking::Client;
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use url::Url;
pub fn client() -> Result<Client> {
    Ok(Client::builder()
        .user_agent(concat!("Prism/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(40))
        .connect_timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()?)
}
pub fn urlsafe(data: impl AsRef<[u8]>) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(data)
}
pub fn random() -> String {
    urlsafe(rand::random::<[u8; 32]>())
}
pub fn canonical_base(input: &str) -> Result<String> {
    let url = Url::parse(input.trim()).context("Enter a complete base URL")?;
    ensure!(
        url.username().is_empty()
            && url.password().is_none()
            && url.fragment().is_none()
            && url.query().is_none(),
        "Use a base URL without credentials, query or fragment"
    );
    let local = match url.host() {
        Some(url::Host::Ipv4(a)) => a.is_loopback(),
        Some(url::Host::Ipv6(a)) => a.is_loopback(),
        Some(url::Host::Domain(n)) => n.eq_ignore_ascii_case("localhost"),
        None => false,
    };
    ensure!(
        url.host().is_some() && (url.scheme() == "https" || url.scheme() == "http" && local),
        "Use HTTPS, or HTTP for a local server"
    );
    Ok(url.as_str().trim_end_matches('/').to_string())
}

pub type Params = HashMap<String, String>;
pub struct Callback {
    listener: TcpListener,
    pub uri: String,
}
impl Callback {
    pub fn bind(path: &str) -> Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let uri = format!("http://{}{path}", listener.local_addr()?);
        listener.set_nonblocking(true)?;
        Ok(Self { listener, uri })
    }
    fn read(&self, stream: &TcpStream) -> Result<Params> {
        // On macOS accepted sockets inherit the listener's nonblocking mode.
        // Wait for the browser's headers using the existing read timeout.
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        let mut request = String::new();
        let mut r = BufReader::new(stream.take(24 * 1024));
        loop {
            let mut line = String::new();
            ensure!(r.read_line(&mut line)? > 0, "Invalid callback");
            if line == "\r\n" {
                break;
            }
            request.push_str(&line);
        }
        let request_line = request.lines().next().unwrap_or_default();
        let mut fields = request_line.split_whitespace();
        ensure!(fields.next() == Some("GET"), "Callback must use GET");
        let target = fields.next().context("Missing callback path")?;
        let host = self.listener.local_addr()?.to_string();
        ensure!(
            request
                .lines()
                .filter_map(|s| s.split_once(':'))
                .any(|(k, v)| k.eq_ignore_ascii_case("host") && v.trim() == host),
            "Wrong callback host"
        );
        ensure!(
            target.starts_with('/') && !target.starts_with("//"),
            "Invalid path"
        );
        let url = Url::parse(&format!("http://{host}{target}"))?;
        ensure!(
            url.path() == Url::parse(&self.uri)?.path(),
            "Unexpected callback path"
        );
        let mut params = Params::new();
        for (k, v) in url.query_pairs() {
            ensure!(
                params.insert(k.into_owned(), v.into_owned()).is_none(),
                "Duplicate parameter"
            );
        }
        Ok(params)
    }
    pub fn wait(self, field: &str, expected: &str, stop: Arc<AtomicBool>) -> Result<Params> {
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(240) {
            ensure!(!stop.load(Ordering::Relaxed), "Authorization cancelled");
            match self.listener.accept() {
                Ok((mut stream, addr)) if addr.ip().is_loopback() => {
                    let params = self.read(&stream);
                    let accepted = params
                        .as_ref()
                        .is_ok_and(|p| p.get(field).is_some_and(|s| s == expected));
                    let (code, msg) = if accepted {
                        (
                            "200 OK",
                            "Return to Prism to finish connecting. You can close this window.",
                        )
                    } else {
                        ("400 Bad Request", "Invalid sign-in callback.")
                    };
                    let _ = write!(
                        stream,
                        "HTTP/1.1 {code}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{msg}",
                        msg.len()
                    );
                    if accepted {
                        let params = params?;
                        if params.contains_key("error") || params.contains_key("denied") {
                            bail!("Sign-in was declined or plan access was unavailable.")
                        }
                        return Ok(params);
                    }
                }
                Ok(_) => continue,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(100))
                }
                Err(e) => return Err(e.into()),
            }
        }
        bail!("The sign-in request timed out. Try again.")
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn base_url_is_scoped() {
        assert_eq!(
            canonical_base("http://127.0.0.1:8888/v1/").unwrap(),
            "http://127.0.0.1:8888/v1"
        );
        assert_eq!(
            canonical_base("https://EXAMPLE.com/api").unwrap(),
            "https://example.com/api"
        );
        for u in [
            "https://user:pass@example.com",
            "file:///tmp/a",
            "http://example.com",
            "https://example.com/v1?key=bad",
        ] {
            assert!(canonical_base(u).is_err())
        }
    }
    #[test]
    fn callback_waits_for_the_rest_of_the_browser_request() -> Result<()> {
        let callback = Callback::bind("/auth/callback")?;
        let addr = callback.listener.local_addr()?;
        let mut browser = TcpStream::connect(addr)?;
        callback.listener.set_nonblocking(false)?;
        let (stream, _) = callback.listener.accept()?;
        // Reproduce the mode inherited from a nonblocking listener on macOS.
        stream.set_nonblocking(true)?;
        browser.write_all(b"GET /auth/callback?state=right HTTP/1.1\r\n")?;
        let headers = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            write!(browser, "Host: {addr}\r\n\r\n")
        });
        let result = callback.read(&stream);
        headers.join().unwrap()?;
        assert_eq!(result?["state"], "right");
        Ok(())
    }
    #[test]
    fn callback_rejects_wrong_state_and_duplicates() -> Result<()> {
        let listener = Callback::bind("/auth/callback")?;
        let path = listener.uri.clone();
        let pending =
            std::thread::spawn(move || listener.wait("state", "right", Default::default()));
        for suffix in [
            "?state=wrong",
            "?state=right&state=wrong",
            "?state=right&code=good",
        ] {
            let resp = client()?.get(format!("{path}{suffix}")).send()?;
            assert_eq!(resp.status().is_success(), suffix.ends_with("good"));
        }
        assert_eq!(pending.join().unwrap()?["code"], "good");
        Ok(())
    }
}
