//! What an OpenRig app asks the operating system for: open a web page, show a folder, and (on
//! Android) HTTP. One call per need, the right mechanism per OS:
//!
//! | | Windows | macOS | Linux | Android |
//! |---|---|---|---|---|
//! | [`open_url`] | `cmd /C start` | `open` | `xdg-open` | `ACTION_VIEW` intent |
//! | [`open_folder`] | Explorer | Finder | `xdg-open` | the Files app at the app's own files (see [`crate::android`]) |
//! | [`http`] | — (WinHTTP in `support` / `updater`) | — (`curl`) | — (`curl`) | `HttpURLConnection` |
//! | [`window`], [`haptic`], [`share_text`], [`motion`] | — | — | — | `OpenRigWindow`, `OpenRigShare`, `OpenRigMotion` |
//! | [`prompt`] | — (an egui field) | — | — | Android's text dialog (`OpenRigPrompt`) |
//! | [`vault`] | — (the app's own: DPAPI, …) | — | — | Android Keystore (`OpenRigVault`) |
//! | [`take_links`], [`watch_links`], [`app_link`] | — | — | — | `VIEW` of the app's scheme (`OpenRigLinks`) |
//!
//! Every call here returns at once; nothing waits on the OS on the caller's thread except
//! [`http`]'s and [`vault`]'s, which are for worker threads.

use std::path::Path;

#[cfg(target_os = "android")]
pub mod http;
pub mod motion;
pub(crate) mod net;
pub mod prompt;
pub mod vault;
pub mod window;

/// A haptic pulse ([`haptic`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Haptic {
    /// A light tick (a key, a pad).
    Tick,
    /// A firmer click (a mode change, a confirmed action).
    Click,
}

/// A haptic pulse; returns at once. Android only (the manifest needs `VIBRATE`); nothing on
/// desktop.
pub fn haptic(h: Haptic) {
    #[cfg(target_os = "android")]
    crate::android::window::haptic(h);
    #[cfg(not(target_os = "android"))]
    let _ = h;
}

/// Shares plain text through Android's share sheet, `subject` as its title. `false` where there's
/// no share sheet (desktop, or an APK with older core Java): offer a save or copy instead.
pub fn share_text(subject: &str, text: &str) -> bool {
    #[cfg(target_os = "android")]
    return crate::android::window::share_text(subject, text);
    #[cfg(not(target_os = "android"))]
    {
        let _ = (subject, text);
        false
    }
}

/// Opens `url` in the default browser. Returns at once; a failure is logged, not reported
/// (there's nothing useful the caller can do about a missing browser). The log names the URL's
/// scheme and host only: a query can carry keys.
pub fn open_url(url: &str) {
    imp::open_url(url)
}

/// `url` without its path, query and fragment (`https://host`), for logs.
pub fn url_for_log(url: &str) -> &str {
    let after_scheme = url.find("://").map_or(0, |i| i + 3);
    let end = url[after_scheme..]
        .find(['/', '?', '#'])
        .map_or(url.len(), |i| after_scheme + i);
    &url[..end]
}

/// The app's own link to `path` (`<package>://<path>`, its scheme being its package name): opening
/// it anywhere brings the app to the front, or starts it, and the link arrives in [`take_links`]
/// and [`watch_links`] with whatever query was added to it. The address a browser returns to
/// after a sign-in (an OAuth `redirect_uri`), say. The manifest needs the intent filter on the
/// activity:
/// `<intent-filter><action android:name="android.intent.action.VIEW" /><category
/// android:name="android.intent.category.DEFAULT" /><category
/// android:name="android.intent.category.BROWSABLE" /><data android:scheme="<package>"
/// /></intent-filter>`. `None` on desktop, or with older core Java in the APK.
pub fn app_link(path: &str) -> Option<String> {
    #[cfg(target_os = "android")]
    {
        if !crate::android::links::available() {
            return None;
        }
        let pkg = crate::android::links::package()?;
        Some(format!("{pkg}://{path}"))
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = path;
        None
    }
}

/// The path of a link into the app: `tone3000` in `<package>://tone3000?code=…`.
pub fn link_path(link: &str) -> &str {
    let rest = link.split_once("://").map_or("", |(_, rest)| rest);
    let end = rest.find(['?', '#']).unwrap_or(rest.len());
    rest[..end].trim_end_matches('/')
}

/// The links into the app whose [`link_path`] is `path`, as they come in, for a shared part that
/// opened something and waits for the way back. The app still gets every link from
/// [`take_links`]. One that came in earlier and wasn't taken yet (it started the app) comes
/// first. `None` where there are no links ([`app_link`]).
pub fn watch_links(path: &str) -> Option<std::sync::mpsc::Receiver<String>> {
    #[cfg(target_os = "android")]
    return crate::android::links::available().then(|| crate::android::links::watch(path));
    #[cfg(not(target_os = "android"))]
    {
        let _ = path;
        None
    }
}

/// Links into the app that came in since the last call ([`app_link`]), oldest first, as
/// `<package>://<path>`. Always empty on desktop. Call it every frame (opening such a link already
/// brings the app to the front; this says which one it was).
pub fn take_links() -> Vec<String> {
    #[cfg(target_os = "android")]
    return crate::android::links::take();
    #[cfg(not(target_os = "android"))]
    Vec::new()
}

/// Shows the folder `path` in the system file manager.
///
/// On Android this opens the system Files app at the app's own files, which core shows there as
/// a storage location named after the product (`OpenRigDocuments`); `path` must be inside the
/// app's data folder. Best effort: the error says why it can't (path outside the app's files, or
/// the app's manifest lacks the provider); a Files app that ignores the request is not seen.
pub fn open_folder(path: &Path) -> Result<(), String> {
    imp::open_folder(path)
}

/// Fetches raw bytes over HTTPS from `url` on a worker thread.
///
/// Rejects non-HTTPS URLs, bounds the response to `max_bytes`, and returns `Ok(body)` only for
/// HTTP 200 responses.
pub fn fetch_https_bytes(
    url: &str,
    user_agent: &str,
    timeout_ms: i32,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    if !url.starts_with("https://") {
        return Err(format!("HTTPS is required for {}", url_for_log(url)));
    }
    let (status, body) = net::get_bytes(url, user_agent, &[], timeout_ms, Some(max_bytes))?;
    if status == 200 {
        Ok(body)
    } else {
        Err(format!("HTTP {status} from {}", url_for_log(url)))
    }
}

#[cfg(windows)]
mod imp {
    use std::path::Path;

    pub fn open_url(url: &str) {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = std::process::Command::new("cmd.exe")
            .args(["/C", "start", "", url])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }

    pub fn open_folder(path: &Path) -> Result<(), String> {
        std::process::Command::new("explorer.exe")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

#[cfg(all(not(windows), not(target_os = "android")))]
mod imp {
    use std::path::Path;

    #[cfg(target_os = "macos")]
    const OPENER: &str = "open";
    #[cfg(not(target_os = "macos"))]
    const OPENER: &str = "xdg-open";

    pub fn open_url(url: &str) {
        let _ = std::process::Command::new(OPENER).arg(url).spawn();
    }

    pub fn open_folder(path: &Path) -> Result<(), String> {
        std::process::Command::new(OPENER)
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

#[cfg(target_os = "android")]
mod imp {
    pub use crate::android::documents::open_folder;
    pub use crate::android::intents::open_url;
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_links_path_is_read_with_or_without_what_it_carries() {
        for link in ["com.example.app://tone3000", "com.example.app://tone3000/", "com.example.app://tone3000?code=1&state=2", "com.example.app://tone3000/?code=1#x"] {
            assert_eq!(super::link_path(link), "tone3000", "{link}");
        }
        assert_eq!(super::link_path("tone3000"), "", "not a link");
    }

    #[test]
    fn logged_urls_keep_scheme_and_host_only() {
        assert_eq!(
            super::url_for_log(
                "https://www.tone3000.com/api/v1/oauth/authorize?client_id=t3k_pub_x"
            ),
            "https://www.tone3000.com"
        );
        assert_eq!(
            super::url_for_log("http://127.0.0.1:9?code=1"),
            "http://127.0.0.1:9"
        );
        assert_eq!(
            super::url_for_log("intent://tone3000#Intent;end"),
            "intent://tone3000"
        );
        assert_eq!(super::url_for_log("example.com/x"), "example.com");
    }
}
