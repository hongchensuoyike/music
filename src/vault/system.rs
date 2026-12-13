//! Windows, macOS, iOS and Linux: the store Rune already ships (Credential Manager,
//! Keychain, Secret Service). One record per service account, replaced on every save.

use super::{Credential, ACCOUNT, SERVICE};
use rune::credentials::Credentials;

pub fn save(credential: &Credential) -> Result<(), String> {
    let record = credential.encode()?;
    Credentials::system()
        .write_account(SERVICE, ACCOUNT, record.as_bytes())
        .map_err(|error| error.to_string())
}

pub fn load() -> Result<Option<Credential>, String> {
    match Credentials::system().read_account(SERVICE, ACCOUNT) {
        Ok(Some(found)) => Credential::decode(found.secret()).map(Some),
        Ok(None) => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

pub fn remove() -> Result<(), String> {
    Credentials::system()
        .delete_account(SERVICE, ACCOUNT)
        .map(|_removed_from_the_store| ())
        .map_err(|error| error.to_string())
}
