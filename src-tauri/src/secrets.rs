//! The Claude API key, kept only in the operating system's credential store: Windows Credential
//! Manager or the macOS Keychain.

use keyring::{Entry, Error};

const SERVICE: &str = "dev.hover.dictionary";
const ACCOUNT: &str = "claude-api-key";
const STORE_FAILED: &str =
    "Your system's credential store didn't respond, so the key is unchanged.";

/// Checks the shape of a pasted key, so that an obvious slip is caught before it is stored.
fn clean(key: &str) -> Result<&str, &'static str> {
    let key = key.trim();
    if key.is_empty() {
        return Err("Enter an API key first.");
    }
    if !key.chars().all(|c| c.is_ascii_graphic()) {
        return Err("That doesn't look like an API key: it contains spaces or unusual characters.");
    }
    Ok(key)
}

fn entry() -> Result<Entry, Error> {
    Entry::new(SERVICE, ACCOUNT)
}

pub fn save(key: &str) -> Result<(), &'static str> {
    let key = clean(key)?;
    entry()
        .and_then(|entry| entry.set_password(key))
        .map_err(|_| STORE_FAILED)
}

/// Returns `Ok(None)` if no key is stored.
pub fn load() -> Result<Option<String>, &'static str> {
    match entry().and_then(|entry| entry.get_password()) {
        Ok(key) => Ok(Some(key)),
        Err(Error::NoEntry) => Ok(None),
        Err(_) => Err("Hover couldn't read your API key from the system's credential store."),
    }
}

pub fn remove() -> Result<(), &'static str> {
    match entry().and_then(|entry| entry.delete_credential()) {
        Ok(()) | Err(Error::NoEntry) => Ok(()),
        Err(_) => Err(STORE_FAILED),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_pasted_keys() {
        assert_eq!(clean("  test-key-123\r\n"), Ok("test-key-123"));
        assert!(clean("  ").is_err());
        assert!(clean("two words").is_err());
        assert!(clean("kéy").is_err());
    }

    /// Uses the real credential store, under a name of its own, with a made-up value.
    #[test]
    #[ignore = "writes to the system credential store"]
    fn the_credential_store_keeps_a_value() {
        let name = "dev.hover.dictionary.selftest";
        Entry::new(name, "test")
            .unwrap()
            .set_password("made-up")
            .unwrap();
        // A second entry proves that the value is in the store, not in the first object.
        let second = Entry::new(name, "test").unwrap();
        let read = second.get_password();
        second.delete_credential().unwrap();
        assert_eq!(read.unwrap(), "made-up");
        assert!(matches!(second.get_password(), Err(Error::NoEntry)));
    }
}
