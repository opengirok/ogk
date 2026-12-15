use ogk_core::preview::{Error, Result};
use serde::{de::DeserializeOwned, Serialize};

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn entry(service: &str, reference: &str) -> Result<keyring::Entry> {
    keyring::Entry::new(
        &format!("org.opengirok.ogk.preview.{service}.v1"),
        reference,
    )
    .map_err(|_| Error::new("VAULT_UNAVAILABLE"))
}

pub fn save<T: Serialize>(service: &str, reference: &str, value: &T) -> Result<()> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let entry = entry(service, reference)?;
        let bytes = serde_json::to_vec(value)?;
        entry
            .set_secret(&bytes)
            .map_err(|_| Error::new("VAULT_UNAVAILABLE"))?;
        if !matches!(entry.get_secret(), Ok(verified) if bytes == verified) {
            return Err(Error::new("VAULT_UNAVAILABLE"));
        }
        Ok(())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (service, reference, value);
        Err(Error::new("VAULT_UNAVAILABLE"))
    }
}

pub fn get<T: DeserializeOwned>(service: &str, reference: &str) -> Result<T> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let secret = entry(service, reference)?
            .get_secret()
            .map_err(|_| Error::new("VAULT_UNAVAILABLE"))?;
        serde_json::from_slice(&secret).map_err(|_| Error::new("VAULT_UNAVAILABLE"))
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (service, reference);
        Err(Error::new("VAULT_UNAVAILABLE"))
    }
}

pub fn delete(service: &str, reference: &str) -> Result<()> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        match entry(service, reference)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(Error::new("VAULT_UNAVAILABLE")),
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (service, reference);
        Err(Error::new("VAULT_UNAVAILABLE"))
    }
}
