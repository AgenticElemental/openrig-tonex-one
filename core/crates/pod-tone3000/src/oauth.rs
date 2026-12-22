//! Signing in: OAuth 2 with PKCE in the system browser, back to a one-shot listener on
//! `127.0.0.1` (TONE3000 always accepts loopback redirects, any port). The browser shows
//! TONE3000's own pages: sign-in or sign-up (email and a code), then its tone picker. Where the
//! system suspends an app behind the browser, the reply comes back as a link instead
//! ([`crate::app_link`]).

use crate::crypto::{base64url, random, sha256, url_decode, url_encode};
use crate::{http, key, AppInfo, Error, API};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tokens {
    pub access_token: String,
    pub refresh_token: String,
    /// Unix seconds.
    pub expires_at: u64,
}

impl Tokens {
    fn from_response(body: &[u8]) -> Result<Tokens, Error> {
        #[derive(Deserialize)]
        struct R {
            access_token: String,
            refresh_token: String,
            expires_in: Option<u64>,
        }
        let r: R = serde_json::from_slice(body).map_err(|e| Error::Other(format!("unexpected token response: {e}")))?;
        let expires_at = now() + r.expires_in.unwrap_or(3600);
        Ok(Tokens { access_token: r.access_token, refresh_token: r.refresh_token, expires_at })
    }

    /// True within a minute of expiry.
    pub fn stale(&self) -> bool {
        now() + 60 >= self.expires_at
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// What the picker offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Format {
    #[default]
    Nam,
    Ir,
}

impl Format {
    pub fn param(self) -> &'static str {
        match self {
            Format::Nam => "nam",
            Format::Ir => "ir",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Filter {
    pub format: Format,
    /// NAM A2 captures only (without it TONE3000 lists A1 and custom ones).
    pub a2: bool,
}

/// What the browser came back with (to the loopback address or the app's link).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Callback {
    pub code: Option<String>,
    pub state: Option<String>,
    pub tone_id: Option<u64>,
    pub error: Option<String>,
    pub canceled: bool,
}

impl Callback {
    pub fn parse(query: &str) -> Callback {
        let mut c = Callback::default();
        for pair in query.split('&') {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            let v = url_decode(v);
            match k {
                "code" => c.code = Some(v),
                "state" => c.state = Some(v),
                "tone_id" => c.tone_id = v.parse().ok(),
                "error" => c.error = Some(v),
                "canceled" => c.canceled = v == "true",
                _ => {}
            }
        }
        c
    }
}

/// One sign-in the browser is out on: what its reply must match, and what turns the reply into
/// tokens.
#[derive(Serialize, Deserialize)]
pub(crate) struct Attempt {
    verifier: String,
    state: String,
    /// Where the browser comes back to.
    redirect: String,
    /// TONE3000's tone picker after signing in, and what it offers.
    pick: Option<Filter>,
    /// Unix seconds.
    started_at: u64,
}

impl Attempt {
    pub(crate) fn new(redirect: &str, pick: Option<Filter>) -> Attempt {
        Attempt { verifier: base64url(&random(32)), state: base64url(&random(16)), redirect: redirect.to_string(), pick, started_at: now() }
    }

    /// The page to open in the browser.
    pub(crate) fn url(&self, key: &str) -> String {
        let challenge = base64url(&sha256(self.verifier.as_bytes()));
        match self.pick {
            Some(filter) => authorize_url(key, &self.redirect, &challenge, &self.state, filter),
            None => sign_in_url(key, &self.redirect, &challenge, &self.state),
        }
    }

    pub(crate) fn is_answered_by(&self, cb: &Callback) -> bool {
        cb.state.as_deref() == Some(self.state.as_str())
    }

    pub(crate) fn older_than(&self, age: Duration) -> bool {
        now().saturating_sub(self.started_at) > age.as_secs()
    }

    #[cfg(test)]
    pub(crate) fn state(&self) -> &str {
        &self.state
    }

    /// The reply's code turned into tokens.
    pub(crate) fn finish(self, app: &AppInfo, key: &str, cb: Callback) -> Result<Selected, Error> {
        if !self.is_answered_by(&cb) {
            return Err(Error::Other("the sign-in reply didn't match this request; try again".into()));
        }
        if let Some(e) = cb.error {
            return Err(Error::Other(if e == "access_denied" { "Access wasn't allowed on TONE3000.".into() } else { format!("TONE3000 said: {e}") }));
        }
        let Some(code) = cb.code else {
            return Err(Error::Other("TONE3000 was closed before signing in.".into()));
        };
        let body = format!(
            "grant_type=authorization_code&code={}&code_verifier={}&redirect_uri={}&client_id={}",
            url_encode(&code),
            url_encode(&self.verifier),
            url_encode(&self.redirect),
            url_encode(key)
        );
        let tokens = token_request(&app.user_agent, &body)?;
        Ok(Selected { tokens, picking: self.pick.is_some(), tone_id: if cb.canceled { None } else { cb.tone_id } })
    }
}

pub fn authorize_url(key: &str, redirect: &str, challenge: &str, state: &str, filter: Filter) -> String {
    let mut url = format!(
        "{API}/oauth/authorize?client_id={}&redirect_uri={}&response_type=code&code_challenge={challenge}&code_challenge_method=S256&state={state}&prompt=select_tone&format={}&preview=true&menubar=true",
        url_encode(key),
        url_encode(redirect),
        filter.format.param(),
    );
    if filter.a2 && filter.format == Format::Nam {
        url.push_str("&architecture=2");
    }
    url
}

/// The address for signing in only (TONE3000's "standard authorization": no `prompt`, so no tone
/// picker; the browser comes back as soon as the user is signed in).
pub fn sign_in_url(key: &str, redirect: &str, challenge: &str, state: &str) -> String {
    format!(
        "{API}/oauth/authorize?client_id={}&redirect_uri={}&response_type=code&code_challenge={challenge}&code_challenge_method=S256&state={state}&menubar=true",
        url_encode(key),
        url_encode(redirect),
    )
}

/// The outcome of the browser round trip.
pub struct Selected {
    pub tokens: Tokens,
    /// Whether TONE3000's tone picker was part of it.
    pub picking: bool,
    /// The tone picked (None: the picker was closed after signing in).
    pub tone_id: Option<u64>,
}

/// [`select_tone_for`] as the generic app ([`AppInfo::generic`]: "Back to OpenRig").
pub fn select_tone(key: &str, filter: Filter, cancel: &AtomicBool, opened: impl FnOnce(&str)) -> Result<Selected, Error> {
    select_tone_for(&AppInfo::generic(), key, filter, cancel, opened)
}

/// [`select_tone_for`] as the generic app, with the browser's "back to" page naming `app_name`.
pub fn select_tone_as(app_name: &str, key: &str, filter: Filter, cancel: &AtomicBool, opened: impl FnOnce(&str)) -> Result<Selected, Error> {
    let app = AppInfo { name: app_name.to_string(), ..AppInfo::generic() };
    select_tone_for(&app, key, filter, cancel, opened)
}

/// Opens TONE3000's sign-in and tone picker in the browser and waits (up to 10 minutes, or
/// until `cancel`) for the user to come back. `key` is the app's publishable key. `opened` gets
/// the page's address (to open it again if the tab is lost). The page the browser lands on
/// afterwards says "Back to <app name>"; requests carry the app's user agent.
pub fn select_tone_for(app: &AppInfo, key: &str, filter: Filter, cancel: &AtomicBool, opened: impl FnOnce(&str)) -> Result<Selected, Error> {
    sign_in(app, key, Some(filter), cancel, opened)
}

/// Opens TONE3000's sign-in in the browser, with no tone picker after it, and waits as
/// [`select_tone_for`] does. For work that needs the account only (a list of known tones).
pub fn sign_in_for(app: &AppInfo, key: &str, cancel: &AtomicBool, opened: impl FnOnce(&str)) -> Result<Tokens, Error> {
    sign_in(app, key, None, cancel, opened).map(|s| s.tokens)
}

/// [`select_tone_for`] with `pick`, [`sign_in_for`] without.
pub fn sign_in(app: &AppInfo, key: &str, pick: Option<Filter>, cancel: &AtomicBool, opened: impl FnOnce(&str)) -> Result<Selected, Error> {
    let key = key::check(key).map_err(|e| Error::Other(e.to_string()))?;
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| Error::Other(format!("couldn't listen for the sign-in: {e}")))?;
    let port = listener.local_addr().map_err(|e| Error::Other(e.to_string()))?.port();
    let attempt = Attempt::new(&format!("http://127.0.0.1:{port}/callback"), pick);
    let url = attempt.url(key);
    open_browser(&url)?;
    opened(&url);
    let cb = wait_for_callback(&listener, &done_page(&app.name), cancel, Duration::from_secs(600))?;
    attempt.finish(app, key, cb)
}

/// [`refresh_for`] as the generic app.
pub fn refresh(key: &str, tokens: &Tokens) -> Result<Tokens, Error> {
    refresh_for(&AppInfo::generic(), key, tokens)
}

/// A fresh access token from the refresh token; `SignedOut` if that has expired too.
pub fn refresh_for(app: &AppInfo, key: &str, tokens: &Tokens) -> Result<Tokens, Error> {
    let body = format!("grant_type=refresh_token&refresh_token={}&client_id={}", url_encode(&tokens.refresh_token), url_encode(key.trim()));
    token_request(&app.user_agent, &body).map_err(|e| match e {
        Error::Http(400, _) | Error::Http(401, _) => Error::SignedOut,
        e => e,
    })
}

fn token_request(user_agent: &str, body: &str) -> Result<Tokens, Error> {
    let url = http::Url::parse(&format!("{API}/oauth/token")).map_err(Error::Other)?;
    let headers = [("User-Agent", user_agent), ("Content-Type", "application/x-www-form-urlencoded"), ("Accept", "application/json")];
    let r = http::send("POST", &url, &headers, body.as_bytes()).map_err(Error::Network)?;
    if !r.ok() {
        return Err(Error::from_status(r.status, &r.body));
    }
    Tokens::from_response(&r.body)
}

fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

/// The page the browser shows once TONE3000 sends the user back.
fn done_page(app_name: &str) -> String {
    let name = html_escape(app_name);
    format!(
        "<!doctype html><meta charset=utf-8><meta name=viewport content=\"width=device-width,initial-scale=1\"><title>{name}</title>\
<body style=\"font-family:sans-serif;background:#16181d;color:#e6e6e6;display:grid;place-items:center;height:90vh;text-align:center\">\
<div><h2>Back to {name}</h2><p>You can close this tab.</p></div>"
    )
}

fn wait_for_callback(listener: &TcpListener, page: &str, cancel: &AtomicBool, timeout: Duration) -> Result<Callback, Error> {
    listener.set_nonblocking(true).map_err(|e| Error::Other(e.to_string()))?;
    let deadline = Instant::now() + timeout;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Canceled);
        }
        if Instant::now() > deadline {
            return Err(Error::Other("timed out waiting for the browser".into()));
        }
        match listener.accept() {
            Ok((stream, _)) => {
                if let Some(cb) = answer(stream, page) {
                    return Ok(cb);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => return Err(Error::Other(e.to_string())),
        }
    }
}

/// Reads one request; the callback's query if it is `/callback`, else answers 404 (favicon…).
fn answer(mut stream: TcpStream, page: &str) -> Option<Callback> {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut buf = Vec::new();
    let mut chunk = [0u8; 2048];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") && buf.len() < 16 * 1024 {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    }
    let text = String::from_utf8_lossy(&buf);
    let target = text.lines().next().and_then(|l| l.split_whitespace().nth(1)).unwrap_or("");
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let (status, body) = if path == "/callback" { ("200 OK", page) } else { ("404 Not Found", "") };
    let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    (path == "/callback").then(|| Callback::parse(query))
}

/// Opens a web page in the user's browser.
pub fn open_browser(url: &str) -> Result<(), Error> {
    #[cfg(target_os = "android")]
    {
        // An ACTION_VIEW intent through openrig-core.
        crate::android::open_url(url);
        Ok(())
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        let w = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
        let (op, file) = (w("open"), w(url));
        // SAFETY: NUL-terminated wide strings that outlive the call.
        let r = unsafe { ShellExecuteW(std::ptr::null_mut(), op.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), 1) };
        // Values above 32 mean success.
        if r as usize > 32 {
            Ok(())
        } else {
            Err(Error::Other("couldn't open the browser".into()))
        }
    }
    #[cfg(target_os = "macos")]
    {
        // `open` hands the URL to Launch Services, i.e. the user's default browser.
        match std::process::Command::new("/usr/bin/open").arg(url).status() {
            Ok(s) if s.success() => Ok(()),
            _ => Err(Error::Other("couldn't open the browser".into())),
        }
    }
    #[cfg(all(not(windows), not(target_os = "macos"), not(target_os = "android")))]
    {
        // `xdg-open` hands the URL to the desktop's default browser.
        match std::process::Command::new("xdg-open").arg(url).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status() {
            Ok(s) if s.success() => Ok(()),
            _ => Err(Error::Other("couldn't open the browser (is xdg-open installed?)".into())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn done_page_names_the_app() {
        assert!(done_page("OpenRig Standalone").contains("<h2>Back to OpenRig Standalone</h2>"));
        assert!(done_page("A<b>").contains("Back to A&lt;b&gt;"));
    }

    #[test]
    fn sign_in_refuses_a_secret_key_before_opening_anything() {
        let r = select_tone_for(&AppInfo::generic(), "t3k_sec_x", Filter { format: Format::Nam, a2: true }, &AtomicBool::new(false), |_| panic!("opened"));
        assert!(matches!(r, Err(Error::Other(m)) if m.contains("secret key")));
    }

    #[test]
    fn an_attempt_opens_the_page_it_stands_for_and_takes_only_its_own_reply() {
        let link = "fun.askit.openrig.test://tone3000";
        let a = Attempt::new(link, None);
        let url = a.url("t3k_pub_x");
        assert!(url.contains("redirect_uri=fun.askit.openrig.test%3A%2F%2Ftone3000&"), "{url}");
        assert!(url.contains(&format!("state={}", a.state)) && !url.contains("prompt="));
        assert!(!url.contains(&a.verifier), "the verifier stays here");
        assert!(Attempt::new(link, Some(Filter { format: Format::Ir, a2: false })).url("k").contains("prompt=select_tone&format=ir"));
        let cb = |state: &str, error: Option<&str>| Callback { state: Some(state.into()), error: error.map(Into::into), ..Callback::default() };
        let finish = |cb| Attempt { state: "mine".into(), ..Attempt::new(link, None) }.finish(&AppInfo::generic(), "t3k_pub_x", cb).err().unwrap().to_string();
        assert!(finish(cb("other", None)).contains("didn't match"));
        assert!(finish(cb("mine", Some("access_denied"))).contains("wasn't allowed"));
        assert!(finish(cb("mine", None)).contains("closed before signing in"));
        assert!(!a.older_than(Duration::from_secs(60)));
        assert!(Attempt { started_at: now() - 61, ..a }.older_than(Duration::from_secs(60)));
    }

    #[test]
    fn callback_query_parses() {
        let c = Callback::parse("code=ab%2Bc&state=xy&tone_id=42&canceled=false");
        assert_eq!(c, Callback { code: Some("ab+c".into()), state: Some("xy".into()), tone_id: Some(42), error: None, canceled: false });
        assert!(Callback::parse("canceled=true&state=s").canceled);
        assert_eq!(Callback::parse("error=access_denied").error.as_deref(), Some("access_denied"));
    }

    #[test]
    fn authorize_url_has_pkce_select_and_filters() {
        let u = authorize_url("t3k_pub_x", "http://127.0.0.1:9/callback", "CH", "ST", Filter { format: Format::Nam, a2: true });
        assert!(u.starts_with("https://www.tone3000.com/api/v1/oauth/authorize?client_id=t3k_pub_x&redirect_uri=http%3A%2F%2F127.0.0.1%3A9%2Fcallback"));
        for part in ["response_type=code", "code_challenge=CH", "code_challenge_method=S256", "state=ST", "prompt=select_tone", "format=nam", "architecture=2"] {
            assert!(u.contains(part), "{part} missing from {u}");
        }
        let ir = authorize_url("k", "r", "c", "s", Filter { format: Format::Ir, a2: true });
        assert!(ir.contains("format=ir") && !ir.contains("architecture"));
    }

    #[test]
    fn sign_in_url_has_pkce_and_no_picker() {
        let u = sign_in_url("t3k_pub_x", "http://127.0.0.1:9/callback", "CH", "ST");
        for part in ["client_id=t3k_pub_x", "response_type=code", "code_challenge=CH", "code_challenge_method=S256", "state=ST"] {
            assert!(u.contains(part), "{part} missing from {u}");
        }
        assert!(!u.contains("prompt") && !u.contains("format="), "no picker: {u}");
    }

    #[test]
    fn loopback_answers_the_callback_and_skips_other_requests() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let client = std::thread::spawn(move || {
            for path in ["/favicon.ico", "/callback?code=c1&state=s1&tone_id=7"] {
                let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
                write!(s, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
                let mut reply = String::new();
                s.read_to_string(&mut reply).unwrap();
                assert!(reply.starts_with(if path == "/favicon.ico" { "HTTP/1.1 404" } else { "HTTP/1.1 200" }));
            }
        });
        let cb = wait_for_callback(&listener, &done_page("OpenRig"), &AtomicBool::new(false), Duration::from_secs(10)).unwrap();
        client.join().unwrap();
        assert_eq!((cb.code.as_deref(), cb.tone_id), (Some("c1"), Some(7)));
    }
}
