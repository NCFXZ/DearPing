use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Nonce,
};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use hkdf::Hkdf;
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use thiserror::Error;

const HKDF_SALT: &[u8] = b"DearPing:E2EE:Salt:v1";
const ROOM_INFO: &[u8] = b"dearping:room-topic:v1";
const KEY_INFO: &[u8] = b"dearping:aes256gcm:v1";
const ENVELOPE_VERSION: u8 = 1;

#[derive(Debug, Error)]
pub enum CryptoError {
    #[error("pairing secret cannot be empty")]
    EmptySecret,
    #[error("key derivation failed")]
    KeyDerivation,
    #[error("encryption failed")]
    EncryptionFailed,
    #[error("decryption failed (wrong secret or tampered payload)")]
    DecryptionFailed,
    #[error("unsupported envelope version: {0}")]
    UnsupportedVersion(u8),
    #[error("invalid base64 or nonce length")]
    InvalidEncoding,
}

#[derive(Debug, Clone)]
pub struct RoomKeys {
    /// Anonymous hex room identifier derived from the pairing secret.
    pub room_id: String,
    /// 256-bit symmetric encryption key for AES-256-GCM.
    pub enc_key: [u8; 32],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EncryptedEnvelope {
    pub v: u8,
    /// Base64-encoded 96-bit random nonce.
    pub n: String,
    /// Base64-encoded AES-256-GCM ciphertext + auth tag.
    pub c: String,
}

/// Generates a readable high-entropy pairing code like `DP-A7K9-M2QX-8R4V`.
pub fn generate_pairing_code() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut bytes = [0u8; 12];
    OsRng.fill_bytes(&mut bytes);
    let chars: Vec<char> = bytes
        .iter()
        .map(|b| ALPHABET[(*b as usize) % ALPHABET.len()] as char)
        .collect();
    format!(
        "DP-{}-{}-{}",
        chars[0..4].iter().collect::<String>(),
        chars[4..8].iter().collect::<String>(),
        chars[8..12].iter().collect::<String>(),
    )
}

/// Generates a public-key address. Persist its Identity separately when it is used.
pub fn generate_friend_code() -> String {
    crate::friend_crypto::Identity::generate().friend_code()
}

/// Accepts pasted codes with any case, spaces or dashes; returns the canonical form.
pub fn normalize_friend_code(raw: &str) -> Option<String> {
    crate::friend_crypto::normalize_friend_code(raw)
}

/// Public routing envelope only. Confidentiality/authentication comes from the
/// independently sealed v2 request and its request-bound control credentials.
pub fn derive_friend_inbox_keys(code: &str) -> Result<RoomKeys, CryptoError> {
    let code = normalize_friend_code(code).ok_or(CryptoError::EmptySecret)?;
    derive_room_keys(&format!("DearPing:friend-inbox:v2:{code}"))
}

/// Normalizes a pairing secret (trims outer whitespace) and derives an anonymous room ID + AES-256 key.
pub fn derive_room_keys(secret: &str) -> Result<RoomKeys, CryptoError> {
    let normalized = secret.trim();
    if normalized.is_empty() {
        return Err(CryptoError::EmptySecret);
    }

    let hk = Hkdf::<Sha256>::new(Some(HKDF_SALT), normalized.as_bytes());
    let mut room_bytes = [0u8; 16];
    hk.expand(ROOM_INFO, &mut room_bytes)
        .map_err(|_| CryptoError::KeyDerivation)?;

    let mut enc_key = [0u8; 32];
    hk.expand(KEY_INFO, &mut enc_key)
        .map_err(|_| CryptoError::KeyDerivation)?;

    Ok(RoomKeys {
        room_id: hex::encode(room_bytes),
        enc_key,
    })
}

pub fn encrypt_payload(
    enc_key: &[u8; 32],
    aad: &[u8],
    plaintext: &[u8],
) -> Result<EncryptedEnvelope, CryptoError> {
    let cipher = Aes256Gcm::new_from_slice(enc_key).map_err(|_| CryptoError::EncryptionFailed)?;
    let mut nonce_bytes = [0u8; 12];
    OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);

    let ciphertext = cipher
        .encrypt(
            nonce,
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|_| CryptoError::EncryptionFailed)?;

    Ok(EncryptedEnvelope {
        v: ENVELOPE_VERSION,
        n: BASE64.encode(nonce_bytes),
        c: BASE64.encode(ciphertext),
    })
}

pub fn decrypt_payload(
    enc_key: &[u8; 32],
    aad: &[u8],
    envelope: &EncryptedEnvelope,
) -> Result<Vec<u8>, CryptoError> {
    if envelope.v != ENVELOPE_VERSION {
        return Err(CryptoError::UnsupportedVersion(envelope.v));
    }

    if envelope.n.len() != 16 { return Err(CryptoError::InvalidEncoding); }
    let nonce_bytes = BASE64
        .decode(&envelope.n)
        .map_err(|_| CryptoError::InvalidEncoding)?;
    if nonce_bytes.len() != 12 {
        return Err(CryptoError::InvalidEncoding);
    }
    let ciphertext = BASE64
        .decode(&envelope.c)
        .map_err(|_| CryptoError::InvalidEncoding)?;

    let cipher = Aes256Gcm::new_from_slice(enc_key).map_err(|_| CryptoError::DecryptionFailed)?;
    let nonce = Nonce::from_slice(&nonce_bytes);

    cipher
        .decrypt(
            nonce,
            Payload {
                msg: &ciphertext,
                aad,
            },
        )
        .map_err(|_| CryptoError::DecryptionFailed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tampered_envelopes_are_rejected_and_repeated_plaintexts_use_unique_nonces() {
        let key=derive_room_keys("test-adversarial-envelope").unwrap().enc_key;
        let good=encrypt_payload(&key,b"topic",b"same plaintext").unwrap();
        let mut changed=good.clone();changed.v=2;assert!(decrypt_payload(&key,b"topic",&changed).is_err());
        for n in [String::new(),"A".repeat(15),"A".repeat(17),"!".repeat(16),"A".repeat(1024*1024)] {
            changed=good.clone();changed.n=n;assert!(decrypt_payload(&key,b"topic",&changed).is_err());
        }
        for c in [String::new(),"!".into(),"AAAA".into()] {
            changed=good.clone();changed.c=c;assert!(decrypt_payload(&key,b"topic",&changed).is_err());
        }
        let mut ciphertext=BASE64.decode(&good.c).unwrap();ciphertext[0]^=1;changed=good.clone();changed.c=BASE64.encode(ciphertext);
        assert!(decrypt_payload(&key,b"topic",&changed).is_err());
        let nonces:std::collections::HashSet<_>=(0..1000).map(|_|encrypt_payload(&key,b"topic",b"same plaintext").unwrap().n).collect();
        assert_eq!(nonces.len(),1000);
    }

    #[test]
    fn round_trip_e2ee_succeeds_and_rejects_wrong_key_or_aad() {
        let secret = generate_pairing_code();
        assert!(secret.starts_with("DP-"));
        assert_eq!(secret.len(), 17);

        let keys = derive_room_keys(&secret).unwrap();
        let aad = format!("dearping/v1/{}/live/dev-1", keys.room_id);
        let msg = b"hello dearping \xe6\x88\x91\xe6\x83\xb3\xe4\xbd\xa0\xe5\x95\xa6!!";

        let env = encrypt_payload(&keys.enc_key, aad.as_bytes(), msg).unwrap();
        let decoded = decrypt_payload(&keys.enc_key, aad.as_bytes(), &env).unwrap();
        assert_eq!(decoded, msg);

        // Wrong AAD must fail
        assert!(decrypt_payload(&keys.enc_key, b"other/topic", &env).is_err());

        // Wrong key must fail
        let other = derive_room_keys("DP-AAAA-BBBB-CCCC").unwrap();
        assert!(decrypt_payload(&other.enc_key, aad.as_bytes(), &env).is_err());
    }
}
