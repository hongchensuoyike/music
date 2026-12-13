//! The R2 credential at rest: the platform's own vault, never a file.
//!
//! `settings.json` keeps the non-secret half of the connection — the account and the bucket —
//! and never carries the access key or the secret. Those live in the store the operating system
//! already protects:
//!
//! | Target      | Vault                                                               |
//! |-------------|---------------------------------------------------------------------|
//! | Windows     | Credential Manager (a DPAPI-protected, per-user credential)         |
//! | macOS / iOS | Keychain (generic password)                                         |
//! | Linux       | Secret Service (GNOME Keyring, KWallet)                             |
//! | Android     | Android Keystore: the AES key is the Keystore's, the record is ciphertext in shared preferences |
//!
//! Rune's `rune::credentials` module covers Windows, macOS, iOS and Linux, so
//! those targets add no dependency; Android has no backend there, so that target talks to the
//! Keystore through `keyring-core` (see `android.rs`). Both paths hand the store opaque bytes:
//! the vault is never taught what a credential looks like.
//!
//! Every call blocks — a Keychain read may even show a system prompt — so the startup read runs
//! on a worker thread through [`Latest`](rune::Latest) and the writes that follow a button press
//! run on the frame's own thread.

use serde::{Deserialize, Serialize};

/// The service name the platform store files this app's record under.
pub const SERVICE: &str = "music/r2";
/// The account inside that service.
pub const ACCOUNT: &str = "@r2-credential";

/// The pair an R2 request is signed with.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Credential {
    pub access_key: String,
    pub secret_key: String,
}

impl Credential {
    /// The record to store. JSON keeps the two names apart without a delimiter, so neither
    /// half's own bytes can be mistaken for the boundary.
    fn encode(&self) -> Result<String, String> {
        serde_json::to_string(self).map_err(|error| error.to_string())
    }

    /// Reads a record back. A record the app can't use is reported, never half-applied: the
    /// vault is not a place to guess at.
    fn decode(record: &[u8]) -> Result<Self, String> {
        let credential: Self = serde_json::from_slice(record)
            .map_err(|_| crate::t!("error.vault_damaged").to_string())?;
        if credential.access_key.trim().is_empty() || credential.secret_key.trim().is_empty() {
            return Err(crate::t!("error.vault_damaged").to_string());
        }
        Ok(credential)
    }
}

/// Stores the pair, replacing whatever the store held for this device.
pub fn save(credential: &Credential) -> Result<(), String> {
    platform::save(credential)
}

/// Reads the pair; `None` means the store has nothing for this device.
pub fn load() -> Result<Option<Credential>, String> {
    platform::load()
}

/// Drops the pair. A record that is already gone is not an error: the caller wanted it gone.
pub fn remove() -> Result<(), String> {
    platform::remove()
}

#[cfg(test)]
#[path = "memory.rs"]
mod platform;
#[cfg(all(not(test), target_os = "android"))]
#[path = "android.rs"]
mod platform;
#[cfg(all(not(test), not(target_os = "android")))]
#[path = "system.rs"]
mod platform;

/// Empties the test store, so one test's credential never seeds the next.
#[cfg(test)]
pub fn forget() {
    platform::clear();
}

/// Serialises the tests that touch the store: it is process-wide, exactly as the platform's is,
/// so two tests must never hold a record at the same moment.
#[cfg(test)]
pub fn lock() -> std::sync::MutexGuard<'static, ()> {
    static HELD: std::sync::Mutex<()> = std::sync::Mutex::new(());
    HELD.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::platform;
    use super::*;

    #[test]
    fn the_store_keeps_one_record_and_remove_forgets_it() {
        let _held = lock();
        forget();
        assert_eq!(load().unwrap(), None);
        let pair = Credential {
            access_key: "access".into(),
            secret_key: "secret".into(),
        };
        save(&pair).unwrap();
        assert_eq!(load().unwrap(), Some(pair));
        // A second save replaces the record instead of adding one.
        let next = Credential {
            access_key: "another".into(),
            secret_key: "pair".into(),
        };
        save(&next).unwrap();
        assert_eq!(load().unwrap(), Some(next));
        remove().unwrap();
        assert_eq!(load().unwrap(), None);
        // A record that is already gone is not an error: the caller wanted it gone.
        remove().unwrap();
        // A record the app can't use — half of it gone, say — is reported, never half-applied.
        platform::save(&Credential {
            access_key: String::new(),
            secret_key: "secret".into(),
        })
        .unwrap();
        assert!(load().is_err());
        forget();
    }
}
