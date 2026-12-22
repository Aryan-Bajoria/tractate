//! Secrets at rest and signed tokens, all derived from one server key.

use std::io::ErrorKind;
use std::path::Path;

use aes_gcm::aead::{Aead, Generate, KeyInit};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

const KEY_FILE: &str = "secret.key";
const NONCE_LEN: usize = 12;

#[derive(Clone)]
pub struct Crypto {
    sealing: Key<Aes256Gcm>,
    signing: [u8; 32],
}

impl Crypto {
    /// Uses `configured` (base64, 32 bytes) or a key file in `data_dir`, created on first start.
    pub fn load(configured: Option<&str>, data_dir: &Path) -> anyhow::Result<Self> {
        let encoded = match configured {
            Some(key) => key.to_owned(),
            None => {
                let path = data_dir.join(KEY_FILE);
                match std::fs::read_to_string(&path) {
                    Ok(key) => key,
                    Err(e) if e.kind() == ErrorKind::NotFound => {
                        let key = STANDARD.encode(rand::random::<[u8; 32]>());
                        write_private(&path, &key)?;
                        key
                    }
                    // A new key here would replace the old one and leave every stored API key unreadable.
                    Err(e) => anyhow::bail!("could not read the key file {}: {e}", path.display()),
                }
            }
        };
        let master: [u8; 32] = STANDARD
            .decode(encoded.trim())
            .ok()
            .and_then(|bytes| bytes.try_into().ok())
            .ok_or_else(|| anyhow::anyhow!("SECRET_KEY must be 32 random bytes, base64-encoded"))?;
        Ok(Self { sealing: derive(&master, b"seal").into(), signing: derive(&master, b"sign") })
    }

    /// AES-256-GCM. The random nonce is stored in front of the ciphertext.
    pub fn seal(&self, plaintext: &str) -> Vec<u8> {
        let nonce = Nonce::generate();
        let sealed = Aes256Gcm::new(&self.sealing).encrypt(&nonce, plaintext.as_bytes()).expect("AES-GCM encryption");
        [nonce.as_slice(), &sealed].concat()
    }

    pub fn open(&self, sealed: &[u8]) -> Option<String> {
        let (nonce, ciphertext) = sealed.split_at_checked(NONCE_LEN)?;
        let nonce = Nonce::try_from(nonce).ok()?;
        let plain = Aes256Gcm::new(&self.sealing).decrypt(&nonce, ciphertext).ok()?;
        String::from_utf8(plain).ok()
    }

    /// A token that carries `payload` and cannot be forged or reused for another purpose.
    pub fn sign(&self, purpose: &str, payload: &str) -> String {
        format!("{}.{}", URL_SAFE_NO_PAD.encode(payload), URL_SAFE_NO_PAD.encode(self.mac(purpose, payload)))
    }

    /// The payload of a token made by `sign` for the same purpose.
    pub fn verify(&self, purpose: &str, token: &str) -> Option<String> {
        let (payload, mac) = token.split_once('.')?;
        let payload = String::from_utf8(URL_SAFE_NO_PAD.decode(payload).ok()?).ok()?;
        let mac = URL_SAFE_NO_PAD.decode(mac).ok()?;
        let mut expected = Hmac::<Sha256>::new_from_slice(&self.signing).ok()?;
        expected.update(purpose.as_bytes());
        expected.update(&[0]);
        expected.update(payload.as_bytes());
        expected.verify_slice(&mac).ok().map(|()| payload)
    }

    fn mac(&self, purpose: &str, payload: &str) -> Vec<u8> {
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.signing).expect("HMAC accepts any key length");
        mac.update(purpose.as_bytes());
        mac.update(&[0]);
        mac.update(payload.as_bytes());
        mac.finalize().into_bytes().to_vec()
    }
}

fn derive(master: &[u8; 32], label: &[u8]) -> [u8; 32] {
    let mut mac = Hmac::<Sha256>::new_from_slice(master).expect("HMAC accepts any key length");
    mac.update(label);
    mac.finalize().into_bytes().into()
}

fn write_private(path: &Path, contents: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?;
    file.write_all(contents.as_bytes())
}

/// A random, URL-safe secret with 256 bits of entropy.
pub fn random_token() -> String {
    URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>())
}

/// What is stored in place of a session token, so a database leak does not expose sessions.
pub fn token_hash(token: &str) -> String {
    Sha256::digest(token.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crypto() -> (Crypto, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        (Crypto::load(None, dir.path()).unwrap(), dir)
    }

    #[test]
    fn sealed_text_opens_only_intact_and_with_the_same_key() {
        let (c, dir) = crypto();
        let sealed = c.seal("sk-secret-value");
        assert!(!sealed.windows(6).any(|w| w == b"secret"));
        assert_ne!(sealed, c.seal("sk-secret-value"), "nonces must differ");
        assert_eq!(c.open(&sealed).as_deref(), Some("sk-secret-value"));

        let mut tampered = sealed.clone();
        *tampered.last_mut().unwrap() ^= 1;
        assert_eq!(c.open(&tampered), None);
        assert_eq!(c.open(&sealed[..5]), None);

        let reloaded = Crypto::load(None, dir.path()).unwrap();
        assert_eq!(reloaded.open(&sealed).as_deref(), Some("sk-secret-value"));
        let (other, _dir) = crypto();
        assert_eq!(other.open(&sealed), None);
    }

    #[test]
    fn key_file_is_private_and_configured_keys_are_validated() {
        use std::os::unix::fs::PermissionsExt;
        let (_, dir) = crypto();
        let mode = std::fs::metadata(dir.path().join(KEY_FILE)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(Crypto::load(Some("too-short"), dir.path()).is_err());
        assert!(Crypto::load(Some(&STANDARD.encode([7u8; 32])), dir.path()).is_ok());
    }

    #[test]
    fn a_key_file_that_cannot_be_read_is_never_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(KEY_FILE);
        std::fs::write(&path, [0xff, 0xfe]).unwrap();
        let error = Crypto::load(None, dir.path()).err().expect("an unreadable key stops the server");
        assert!(error.to_string().contains("could not read the key file"), "{error}");
        assert_eq!(std::fs::read(&path).unwrap(), [0xff, 0xfe]);
    }

    #[test]
    fn signed_tokens_are_bound_to_purpose_and_payload() {
        let (c, _dir) = crypto();
        let token = c.sign("unsubscribe", "user-1");
        assert_eq!(c.verify("unsubscribe", &token).as_deref(), Some("user-1"));
        assert_eq!(c.verify("reset", &token), None);
        let forged = format!("{}.{}", URL_SAFE_NO_PAD.encode("user-2"), token.split_once('.').unwrap().1);
        assert_eq!(c.verify("unsubscribe", &forged), None);
        assert_eq!(c.verify("unsubscribe", "garbage"), None);
    }

    #[test]
    fn tokens_are_random_and_hashes_are_stable() {
        assert_ne!(random_token(), random_token());
        assert_eq!(random_token().len(), 43);
        assert_eq!(token_hash("a"), token_hash("a"));
        assert_eq!(token_hash("a").len(), 64);
    }
}
