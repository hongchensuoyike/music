//! Android: the Keystore.
//!
//! `rune::credentials` reports this platform as unsupported, so the record goes through
//! `keyring-core`'s Android store: it generates an AES key inside the hardware-backed Android
//! Keystore and keeps only the sealed record in the app's shared preferences.
//!
//! That store reads the `Application` context from `ndk-context`, which [`crate::android_jni`]
//! fills in from the `JavaVM` ART hands `JNI_OnLoad`. This is why the app exports its own entry
//! point instead of `rune::android_main!`.

use std::sync::Arc;
use std::sync::OnceLock;

use super::{Credential, ACCOUNT, SERVICE};

/// The store, initialised once per process. The Keystore keeps its key for the app's install
/// lifetime, so the first call is the only expensive one.
fn entry() -> Result<keyring_core::Entry, String> {
    static INIT: OnceLock<Result<(), String>> = OnceLock::new();
    INIT.get_or_init(|| {
        crate::android_jni::ensure_ndk_context()?;
        let store = android_native_keyring_store::Store::new()
            .map_err(|error| format!("Android Keystore: {error}"))?;
        let store: Arc<keyring_core::CredentialStore> = store;
        keyring_core::set_default_store(store);
        Ok(())
    })
    .as_ref()
    .map_err(|error| error.clone())?;
    keyring_core::Entry::new(SERVICE, ACCOUNT).map_err(|error| error.to_string())
}

pub fn save(credential: &Credential) -> Result<(), String> {
    let record = credential.encode()?;
    entry()?
        .set_secret(record.as_bytes())
        .map_err(|error| error.to_string())
}

pub fn load() -> Result<Option<Credential>, String> {
    match entry()?.get_secret() {
        Ok(record) => Credential::decode(&record).map(Some),
        Err(keyring_core::Error::NoEntry) => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

pub fn remove() -> Result<(), String> {
    match entry()?.delete_credential() {
        Ok(()) | Err(keyring_core::Error::NoEntry) => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}
