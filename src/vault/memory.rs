//! The vault tests use: records in this process's memory.
//!
//! Never compiled into the app. A test run must not read or write the machine's real credential
//! store — it would either trip a system prompt or leave a stranger's token behind. The store is
//! keyed the way the platform ones are (service, then account), so a test sees the same one
//! record per account the real store keeps.

use std::sync::Mutex;

use super::{Credential, ACCOUNT, SERVICE};

/// `(service, account, record)`, one row per account: writing replaces rather than appends.
static RECORDS: Mutex<Vec<(String, String, String)>> = Mutex::new(Vec::new());

pub fn save(credential: &Credential) -> Result<(), String> {
    let record = credential.encode()?;
    let mut records = RECORDS.lock().expect("the test vault's lock");
    match records
        .iter_mut()
        .find(|(service, account, _)| service == SERVICE && account == ACCOUNT)
    {
        Some(row) => row.2 = record,
        None => records.push((SERVICE.to_string(), ACCOUNT.to_string(), record)),
    }
    Ok(())
}

pub fn load() -> Result<Option<Credential>, String> {
    let records = RECORDS.lock().expect("the test vault's lock");
    match records
        .iter()
        .find(|(service, account, _)| service == SERVICE && account == ACCOUNT)
    {
        Some((_, _, record)) => Credential::decode(record.as_bytes()).map(Some),
        None => Ok(None),
    }
}

pub fn remove() -> Result<(), String> {
    RECORDS
        .lock()
        .expect("the test vault's lock")
        .retain(|(service, account, _)| service != SERVICE || account != ACCOUNT);
    Ok(())
}

pub fn clear() {
    RECORDS.lock().expect("the test vault's lock").clear();
}
