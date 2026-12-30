//! Password hashes for the users of a shared station (SPEC section 34): Argon2id with a random
//! salt, kept as a PHC string. Slow on purpose, so callers run it in a job (rule 2).

use argon2::Argon2;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};

/// Hash a password with a fresh salt.
pub fn hash_password(password: &str) -> Result<String, String> {
    let mut bytes = [0u8; 16];
    use std::io::Read;
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .map_err(|e| format!("random salt: {e}"))?;
    let salt = SaltString::encode_b64(&bytes).map_err(|e| e.to_string())?;
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| e.to_string())
}

/// Does the password match the hash? A malformed hash matches nothing.
pub fn verify_password(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash)
        .map(|h| {
            Argon2::default()
                .verify_password(password.as_bytes(), &h)
                .is_ok()
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hash_verifies_its_password_only() {
        let a = hash_password("open sesame").unwrap();
        let b = hash_password("open sesame").unwrap();
        assert_ne!(a, b, "a fresh salt each time");
        assert!(verify_password("open sesame", &a));
        assert!(verify_password("open sesame", &b));
        assert!(!verify_password("Open sesame", &a));
        assert!(!verify_password("open sesame", "not a hash"));
        assert!(a.starts_with("$argon2id$"));
    }
}
