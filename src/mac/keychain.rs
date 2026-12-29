//! Encrypts the clipboard history with a key that only the user's own Keychain has.

#[cfg(not(test))]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

// The production key path is excluded from test builds, but the dependency still belongs to this module.
#[cfg(test)]
use security_framework as _;

use aes_gcm::aead::{Aead, KeyInit, OsRng};
use aes_gcm::{AeadCore, Aes256Gcm, Key, Nonce};

/// How long the number is that goes in front of what it was encrypted with.
const NONCE: usize = 12;

static KEY: Mutex<Option<Key<Aes256Gcm>>> = Mutex::new(None);

/// Encrypts something new, or decrypts it again.
pub fn crypt(bytes: &[u8], is_new: bool) -> Option<Vec<u8>> {
    let cipher = Aes256Gcm::new(&key()?);
    if is_new {
        let nonce = Aes256Gcm::generate_nonce(OsRng);
        Some([nonce.to_vec(), cipher.encrypt(&nonce, bytes).ok()?].concat())
    } else {
        let (nonce, rest) = bytes.split_at_checked(NONCE)?;
        cipher.decrypt(Nonce::from_slice(nonce), rest).ok()
    }
}

/// Whether the Keychain gives out the key now. It does not while it is locked.
pub fn has_key() -> bool {
    key().is_some()
}

fn key() -> Option<Key<Aes256Gcm>> {
    #[cfg(test)]
    if IS_LOCKED.get() {
        return None;
    }
    // Held until the key is there, so that two threads cannot make two of them.
    let mut key = KEY.lock().unwrap_or_else(|error| error.into_inner());
    if key.is_none() {
        *key = read_key();
    }
    *key
}

/// The key in the login Keychain. A new one is only made when there is none, because nothing else reads the old history.
/// Any other answer is no key for now.
#[cfg(not(test))]
fn read_key() -> Option<Key<Aes256Gcm>> {
    use security_framework::os::macos::keychain::SecKeychain;
    use security_framework::passwords::{get_generic_password, set_generic_password};
    const SERVICE: &str = "dev.aquitano.bbar";
    const ACCOUNT: &str = "clipboard";
    /// `errSecItemNotFound`
    const NO_KEY: i32 = -25300;
    // After an update the Keychain can ask whether bbar may still have the key. It asks once, at the start, because
    // the window stops until the user answers.
    static HAS_ASKED: AtomicBool = AtomicBool::new(false);
    let _quiet = HAS_ASKED.swap(true, Ordering::Relaxed).then(SecKeychain::disable_user_interaction);
    match get_generic_password(SERVICE, ACCOUNT) {
        Ok(key) => <[u8; 32]>::try_from(key).ok().map(Key::<Aes256Gcm>::from),
        Err(error) if error.code() == NO_KEY => {
            let key = Aes256Gcm::generate_key(OsRng);
            set_generic_password(SERVICE, ACCOUNT, &key).ok()?;
            Some(key)
        }
        Err(_) => None,
    }
}

/// Tests are another program each time they are built, and the Keychain asks before it shares a key.
#[cfg(test)]
fn read_key() -> Option<Key<Aes256Gcm>> {
    Some([7; 32].into())
}

#[cfg(test)]
thread_local! {
    /// Whether this test does not get the key.
    pub static IS_LOCKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
