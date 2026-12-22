//! One small secret in one file, sealed by the app's [`Vault`] (the sign-in, and a sign-in the
//! browser is still out on).

use crate::crypto::Vault;
use crate::Error;
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::path::PathBuf;

pub(crate) struct SealedFile {
    path: PathBuf,
    vault: Vault,
}

impl SealedFile {
    pub(crate) fn new(path: PathBuf, vault: Vault) -> SealedFile {
        SealedFile { path, vault }
    }

    pub(crate) fn vault(&self) -> &Vault {
        &self.vault
    }

    /// Whether something is saved, without unlocking it where unlocking could prompt the user
    /// (`None`: only [`load`](SealedFile::load) can tell).
    pub(crate) fn saved_without_unlocking(&self) -> Option<bool> {
        match std::fs::read(&self.path) {
            Ok(sealed) => self.vault.saved_without_unlocking(&sealed),
            Err(_) => Some(false),
        }
    }

    /// May ask the user to unlock the Keychain / keyring: worker threads only.
    pub(crate) fn load<T: DeserializeOwned>(&self) -> Option<T> {
        let plain = self.vault.unprotect(&std::fs::read(&self.path).ok()?)?;
        serde_json::from_slice(&plain).ok()
    }

    /// The file is replaced in one step (written beside it, then renamed), so a crash mid-write
    /// never leaves a broken one behind.
    pub(crate) fn save<T: Serialize>(&self, value: &T) -> Result<(), Error> {
        let plain = serde_json::to_vec(value).expect("serializes");
        let sealed = self.vault.protect(&plain).ok_or_else(|| Error::Other("couldn't encrypt the sign-in".into()))?;
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let mut tmp = self.path.as_os_str().to_owned();
        tmp.push(".part");
        let tmp = PathBuf::from(tmp);
        std::fs::write(&tmp, sealed).and_then(|_| std::fs::rename(&tmp, &self.path)).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            Error::Other(format!("couldn't save the sign-in: {e}"))
        })
    }

    /// Removes the file and the vault's Keychain / keyring item. Returns at once.
    pub(crate) fn clear(&self) {
        let _ = std::fs::remove_file(&self.path);
        self.vault.forget();
    }
}
