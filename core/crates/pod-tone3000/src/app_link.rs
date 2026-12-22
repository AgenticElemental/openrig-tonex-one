//! Signing in with the reply coming back as a link into the app (`<package>://tone3000?code=…`),
//! which TONE3000 recommends for native apps. For systems that suspend an app the user has left
//! (Android): while the browser is in front, and more so once the user has been to their mail for
//! the code, the app is frozen and its network cut off, so a loopback listener ([`crate::oauth`])
//! never hears the browser. Opening the link brings the app to the front, running, with the reply.
//!
//! If the system closed the app meanwhile, the link starts it again, and [`resume`] finishes the
//! sign-in from what [`PendingSignIn`] kept.
//!
//! Another app could claim the same scheme and see the reply: its code is worth nothing without
//! the verifier (PKCE), which never leaves this app.

use crate::crypto::Vault;
use crate::oauth::{open_browser, Attempt, Callback, Filter, Selected};
use crate::sealed::SealedFile;
use crate::{key, AppInfo, Error};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

/// How long a sign-in waits for its reply (a new account: the mail with the code can take a while).
const LIFETIME: Duration = Duration::from_secs(30 * 60);

/// The sign-in the browser is out on, kept (sealed, in a file and vault item of its own) so a
/// reply that starts the app again can still be used.
pub struct PendingSignIn(SealedFile);

impl PendingSignIn {
    pub fn for_app(path: PathBuf, app: &AppInfo) -> PendingSignIn {
        let own = AppInfo { vault_id: format!("{}.pending", app.vault_id), ..app.clone() };
        PendingSignIn(SealedFile::new(path, Vault::for_app(&own)))
    }

    /// Takes the sign-in `cb` answers, if it is the pending one and not too old. A reply to
    /// something else leaves it pending: any web page can open the app's link.
    fn take(&self, cb: &Callback) -> Option<Attempt> {
        let attempt: Attempt = self.0.load()?;
        if attempt.older_than(LIFETIME) {
            self.0.clear();
            return None;
        }
        attempt.is_answered_by(cb).then(|| {
            self.0.clear();
            attempt
        })
    }
}

/// The reply in `link`, if it is one to `return_link` ([`AppInfo::return_link`]).
pub fn reply(link: &str, return_link: &str) -> Option<Callback> {
    let (address, query) = link.split_once('?')?;
    let same = address.trim_end_matches('/').eq_ignore_ascii_case(return_link.trim_end_matches('/'));
    same.then(|| Callback::parse(query.split('#').next().unwrap_or("")))
}

/// Opens TONE3000's sign-in in the browser (with its tone picker after it, given `pick`) and
/// waits (up to half an hour, or until `cancel`) for the reply, which the app passes on through
/// `replies` as its links come in ([`reply`]). `opened` gets the page's address.
#[allow(clippy::too_many_arguments)]
pub fn sign_in(
    app: &AppInfo,
    key: &str,
    pick: Option<Filter>,
    return_link: &str,
    replies: &Receiver<Callback>,
    pending: &PendingSignIn,
    cancel: &AtomicBool,
    opened: impl FnOnce(&str),
) -> Result<Selected, Error> {
    let key = key::check(key).map_err(|e| Error::Other(e.to_string()))?;
    let attempt = Attempt::new(return_link, pick);
    // Best effort: without it only an app that was closed meanwhile can't finish.
    let _ = pending.0.save(&attempt);
    let url = attempt.url(key);
    let cb = open_browser(&url).and_then(|_| {
        opened(&url);
        wait_for_reply(&attempt, replies, cancel, LIFETIME)
    });
    pending.0.clear();
    attempt.finish(app, key, cb?)
}

/// Finishes a sign-in whose reply started the app again. `None` when the reply isn't to the
/// pending sign-in (an old link, or one from somewhere else).
pub fn resume(app: &AppInfo, key: &str, cb: Callback, pending: &PendingSignIn) -> Option<Result<Selected, Error>> {
    let attempt = pending.take(&cb)?;
    Some(attempt.finish(app, key, cb))
}

fn wait_for_reply(attempt: &Attempt, replies: &Receiver<Callback>, cancel: &AtomicBool, timeout: Duration) -> Result<Callback, Error> {
    let deadline = Instant::now() + timeout;
    loop {
        match replies.recv_timeout(Duration::from_millis(100)) {
            Ok(cb) if attempt.is_answered_by(&cb) => return Ok(cb),
            Ok(_) => {} // not to this sign-in
            Err(RecvTimeoutError::Disconnected) => return Err(Error::Canceled),
            Err(RecvTimeoutError::Timeout) if cancel.load(Ordering::Relaxed) => return Err(Error::Canceled),
            Err(RecvTimeoutError::Timeout) if Instant::now() > deadline => return Err(Error::Other("timed out waiting for the browser".into())),
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    const LINK: &str = "fun.askit.openrig.test://tone3000";

    #[test]
    fn a_reply_is_read_from_the_apps_own_link_only() {
        let cb = reply("fun.askit.openrig.test://tone3000?code=a%2Bb&state=s&tone_id=7#x", LINK).unwrap();
        assert_eq!((cb.code.as_deref(), cb.state.as_deref(), cb.tone_id), (Some("a+b"), Some("s"), Some(7)));
        // A browser may add the slash a host-only address gets.
        assert!(reply("fun.askit.openrig.test://tone3000/?code=a&state=s", LINK).is_some());
        assert!(reply(LINK, LINK).is_none(), "no reply in it");
        assert!(reply("fun.askit.openrig.test://other?code=a&state=s", LINK).is_none());
        assert!(reply("other.app://tone3000?code=a&state=s", LINK).is_none());
    }

    #[test]
    fn waiting_takes_the_reply_to_this_sign_in_and_no_other() {
        let attempt = Attempt::new(LINK, None);
        let (to, replies) = channel();
        to.send(Callback { code: Some("forged".into()), state: Some("other".into()), ..Callback::default() }).unwrap();
        to.send(Callback { code: Some("no state".into()), ..Callback::default() }).unwrap();
        to.send(Callback { code: Some("good".into()), state: Some(attempt.state().into()), ..Callback::default() }).unwrap();
        let go = AtomicBool::new(false);
        let cb = wait_for_reply(&attempt, &replies, &go, Duration::from_secs(5)).unwrap();
        assert_eq!(cb.code.as_deref(), Some("good"));
        assert!(matches!(wait_for_reply(&attempt, &replies, &go, Duration::ZERO), Err(Error::Other(e)) if e.contains("timed out")));
        go.store(true, Ordering::Relaxed);
        assert!(matches!(wait_for_reply(&attempt, &replies, &go, Duration::from_secs(5)), Err(Error::Canceled)));
    }

    /// DPAPI only: on macOS and Linux saving would touch the user's real Keychain / keyring.
    #[cfg(windows)]
    #[test]
    fn a_sign_in_survives_the_app_being_closed_until_its_reply_comes() {
        let dir = std::env::temp_dir().join(format!("pod-tone3000-pending-{}", std::process::id()));
        let store = || PendingSignIn::for_app(dir.join("pending.bin"), &AppInfo::new("Test", "t/1", "test.pod-tone3000"));
        let attempt = Attempt::new(LINK, None);
        store().0.save(&attempt).unwrap();
        let answer = |state: &str| Callback { code: Some("c".into()), state: Some(state.into()), ..Callback::default() };
        assert!(store().take(&answer("other")).is_none(), "someone else's link");
        assert_eq!(store().take(&answer(attempt.state())).unwrap().state(), attempt.state(), "still pending after it");
        assert!(store().take(&answer(attempt.state())).is_none(), "a reply works once");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
