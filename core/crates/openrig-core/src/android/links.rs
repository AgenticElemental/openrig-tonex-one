//! `platform::take_links` and `platform::watch_links` on Android: `OpenRigLinks` hands over each
//! link into the app (a `VIEW` of the app's own scheme) through [`native_link`];
//! [`crate::platform::app_link`] makes one.

use super::jvm;
use crate::platform::link_path;
use jni::objects::{JClass, JString};
use jni::JNIEnv;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Mutex, MutexGuard};

struct Links {
    /// Not taken by the app yet ([`take`]).
    queue: Vec<String>,
    /// Who else gets the links to a path ([`watch`]).
    watchers: Vec<(String, Sender<String>)>,
}

static LINKS: Mutex<Links> = Mutex::new(Links {
    queue: Vec::new(),
    watchers: Vec::new(),
});

fn links() -> MutexGuard<'static, Links> {
    LINKS.lock().unwrap_or_else(|e| e.into_inner())
}

/// `OpenRigLinks.nativeLink`, on Android's main thread.
pub(crate) extern "system" fn native_link<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    uri: JString<'l>,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if let Ok(s) = env.get_string(&uri) {
            let link = String::from(s);
            let mut l = links();
            // A watcher that went away (its receiver dropped) is forgotten here.
            l.watchers
                .retain(|(path, to)| link_path(&link) != path || to.send(link.clone()).is_ok());
            l.queue.push(link);
            drop(l);
            crate::wake::wake();
        }
    }));
}

pub(crate) fn take() -> Vec<String> {
    std::mem::take(&mut links().queue)
}

/// Links to `path` from now on, and the ones already waiting (the link that started the app).
pub(crate) fn watch(path: &str) -> Receiver<String> {
    let (to, from) = channel();
    let mut l = links();
    for link in l.queue.iter().filter(|link| link_path(link) == path) {
        let _ = to.send(link.clone());
    }
    l.watchers.push((path.to_string(), to));
    from
}

/// The app's package name (its link scheme), read once.
pub(crate) fn package() -> Option<&'static str> {
    static PACKAGE: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    PACKAGE
        .get_or_init(|| {
            jvm::with_env(|env, j| {
                let p = env
                    .call_method(
                        j.app_context.as_obj(),
                        "getPackageName",
                        "()Ljava/lang/String;",
                        &[],
                    )?
                    .l()?;
                Ok(String::from(env.get_string(&JString::from(p))?))
            })
            .ok()
        })
        .as_deref()
}

/// Whether the APK's core Java has `OpenRigLinks` (else links never arrive).
pub(crate) fn available() -> bool {
    jvm::get().is_ok_and(|j| j.links.is_some())
}
