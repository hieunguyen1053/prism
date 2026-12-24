use super::SERVICE;
use anyhow::Result;
use std::{
    collections::HashMap,
    fmt,
    sync::{LazyLock, Mutex},
};
use zeroize::Zeroizing;

#[derive(Debug)]
pub(super) struct Unavailable(String);
impl fmt::Display for Unavailable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Could not access the system credential store: {}",
            self.0
        )
    }
}
impl std::error::Error for Unavailable {}

#[cfg(any(test, feature = "visual-tests"))]
static FIXTURES: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);
#[cfg(test)]
thread_local! {pub(super)static DENIED:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}

// Only newly supplied credentials may live here, never a recovered system item.
// The map dies with the application. No alternate credential file is written.
static TEMPORARY: LazyLock<Mutex<HashMap<String, Zeroizing<String>>>> =
    LazyLock::new(Default::default);

pub fn temporary(account: &str) -> bool {
    TEMPORARY.lock().unwrap().contains_key(account)
}
pub fn secret(account: &str) -> Result<Option<String>> {
    if let Some(data) = TEMPORARY.lock().unwrap().get(account) {
        return Ok(Some(data.to_string()));
    }
    #[cfg(test)]
    if DENIED.get() {
        return Err(Unavailable("access was denied".into()).into());
    }
    #[cfg(any(test, feature = "visual-tests"))]
    if cfg!(test) || std::env::var_os("PRISM_HOME").is_some() {
        return Ok(FIXTURES.lock().unwrap().get(account).cloned());
    }
    #[cfg(target_os = "macos")]
    {
        match security_framework::passwords::get_generic_password(SERVICE, account) {
            Ok(bytes) => Ok(Some(String::from_utf8(bytes)?)),
            Err(e) if e.code() == -25300 => Ok(None),
            Err(e) => Err(Unavailable(format!("Keychain error {}", e.code())).into()),
        }
    }
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    {
        let entry =
            keyring::Entry::new(SERVICE, account).map_err(|e| Unavailable(e.to_string()))?;
        match entry.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(Unavailable(e.to_string()).into()),
        }
    }
}
pub fn set_secret(account: &str, data: Option<&str>) -> Result<()> {
    TEMPORARY.lock().unwrap().remove(account);
    #[cfg(test)]
    if DENIED.get() {
        return Err(Unavailable("access was denied".into()).into());
    }
    #[cfg(any(test, feature = "visual-tests"))]
    if cfg!(test) || std::env::var_os("PRISM_HOME").is_some() {
        let mut vault = FIXTURES.lock().unwrap();
        if let Some(data) = data {
            vault.insert(account.to_owned(), data.into());
        } else {
            vault.remove(account);
        }
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(value) = data {
            security_framework::passwords::set_generic_password(SERVICE, account, value.as_bytes())
                .map_err(|e| Unavailable(format!("Keychain error {}", e.code())))?;
        } else if let Err(e) =
            security_framework::passwords::delete_generic_password(SERVICE, account)
            && e.code() != -25300
        {
            return Err(Unavailable(format!("Keychain error {}", e.code())).into());
        }
        Ok(())
    }
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    {
        let entry =
            keyring::Entry::new(SERVICE, account).map_err(|e| Unavailable(e.to_string()))?;
        if let Some(value) = data {
            entry
                .set_password(value)
                .map_err(|e| Unavailable(e.to_string()))?;
            Ok(())
        } else {
            match entry.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(e) => Err(Unavailable(e.to_string()).into()),
            }
        }
    }
}
pub fn store_new(account: &str, data: &str) -> Result<()> {
    if let Err(err) = set_secret(account, Some(data)) {
        if !err.is::<Unavailable>() {
            return Err(err);
        }
        TEMPORARY
            .lock()
            .unwrap()
            .insert(account.into(), Zeroizing::new(data.to_owned()));
    }
    Ok(())
}
