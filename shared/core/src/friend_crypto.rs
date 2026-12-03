//! Private friend-request inboxes. A friend code contains the recipient's complete
//! X25519 public key; it is an address, never a decryption credential.
//!
//! Every request uses fresh ephemeral key material and a fresh nonce. Persist the
//! returned outgoing value unchanged for retries. The room and control secrets
//! are independently derived and never appear in the wire request. This is a
//! versioned X25519/HKDF-SHA256/AES-256-GCM application protocol, not an HPKE API.
use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Nonce,
};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use hkdf::Hkdf;
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;
use thiserror::Error;
use x25519_dalek::{PublicKey, StaticSecret};

const VERSION: u8 = 2;
const FRIEND_PREFIX: &str = "DPF2";
const KDF_SALT: &[u8] = b"DearPing:friend-request:kdf:v2";
const REQUEST_DOMAIN: &[u8] = b"DearPing:friend-request:aad:v2";
const CONTROL_DOMAIN: &[u8] = b"DearPing:friend-control:aad:v2";
const CONTROL_PLAINTEXT: &[u8] = b"DearPing:friend-control:v2";
const MAX_METADATA_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum FriendCryptoError {
    #[error("invalid secure friend code")]
    InvalidFriendCode,
    #[error("invalid friend-request identifier")]
    InvalidRequestId,
    #[error("invalid key, nonce or ciphertext encoding")]
    InvalidEncoding,
    #[error("invalid or noncontributory public key")]
    InvalidPublicKey,
    #[error("unsupported friend protocol version: {0}")]
    UnsupportedVersion(u8),
    #[error("friend-request metadata is too large")]
    RequestTooLarge,
    #[error("friend-request key derivation failed")]
    KeyDerivation,
    #[error("friend-request encryption failed")]
    EncryptionFailed,
    #[error("friend-request authentication failed")]
    AuthenticationFailed,
    #[error("friend-request transcript binding mismatch")]
    BindingMismatch,
}

/// Secret identity material belongs only in local storage and encrypted own-device sync.
#[derive(Clone)]
pub struct Identity {
    secret: StaticSecret,
}

impl fmt::Debug for Identity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Identity").field("public_key", &self.public_key_hex()).finish()
    }
}

impl Identity {
    pub fn generate() -> Self {
        let mut bytes = [0u8; 32];
        OsRng.fill_bytes(&mut bytes);
        Self { secret: StaticSecret::from(bytes) }
    }

    pub fn from_secret_hex(secret: &str) -> Result<Self, FriendCryptoError> {
        Ok(Self { secret: StaticSecret::from(decode_hex32(secret)?) })
    }

    pub fn secret_hex(&self) -> String {
        hex::encode_upper(self.secret.to_bytes())
    }

    pub fn public_key_hex(&self) -> String {
        hex::encode_upper(PublicKey::from(&self.secret).as_bytes())
    }

    pub fn friend_code(&self) -> String {
        format!("{FRIEND_PREFIX}-{}", self.public_key_hex())
    }
}

/// Accept case, whitespace and hyphens when pasting, but never upgrade a legacy
/// public-secret code into an apparently secure request address.
pub fn normalize_friend_code(raw: &str) -> Option<String> {
    if raw.len() > 1024 { return None; }
    let compact: String = raw.chars().filter(|c| !c.is_whitespace() && *c != '-').collect::<String>().to_ascii_uppercase();
    let body = compact.strip_prefix(FRIEND_PREFIX)?;
    let bytes = decode_hex32(body).ok()?;
    checked_public(bytes).ok()?;
    Some(format!("{FRIEND_PREFIX}-{}", hex::encode_upper(bytes)))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SealedRequestWire {
    pub v: u8,
    pub sender_ephemeral_public: String,
    pub recipient_public: String,
    pub nonce: String,
    pub payload: String,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct StoredOutgoing {
    pub ephemeral_secret: String,
    pub wire: SealedRequestWire,
}

impl fmt::Debug for StoredOutgoing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StoredOutgoing").field("wire", &self.wire).finish_non_exhaustive()
    }
}

/// Store with the pending/accepted request so a code reset cannot break its controls.
/// Never expose this value in UI snapshots or public transport metadata.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Credentials {
    pub request_id: String,
    pub binding: String,
    pub room_secret: String,
    pub control_secret: String,
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credentials").field("request_id", &self.request_id).field("binding", &self.binding).finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ControlKind { Approved, Withdrawn }

impl ControlKind {
    fn tag(self) -> u8 {
        match self { Self::Approved => 1, Self::Withdrawn => 2 }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SealedControlWire {
    pub v: u8,
    pub request_id: String,
    pub binding: String,
    pub kind: ControlKind,
    pub nonce: String,
    pub payload: String,
}

struct KeyMaterial {
    request: [u8; 32],
    room: [u8; 32],
    control: [u8; 32],
}

pub fn create_request(recipient_code: &str, request_id: &str, metadata: &[u8])
    -> Result<(StoredOutgoing, SealedRequestWire), FriendCryptoError> {
    if metadata.len() > MAX_METADATA_BYTES { return Err(FriendCryptoError::RequestTooLarge); }
    let code = normalize_friend_code(recipient_code).ok_or(FriendCryptoError::InvalidFriendCode)?;
    let recipient = checked_public(decode_hex32(&code[FRIEND_PREFIX.len() + 1..])?)?;
    let ephemeral = Identity::generate();
    let ephemeral_public = PublicKey::from(&ephemeral.secret);
    let mut nonce = [0u8; 12];
    OsRng.fill_bytes(&mut nonce);
    let aad = request_aad(request_id, recipient.as_bytes(), ephemeral_public.as_bytes(), &nonce)?;
    let keys = derive_keys(&ephemeral.secret, &recipient, &aad)?;
    let wire = SealedRequestWire {
        v: VERSION,
        sender_ephemeral_public: hex::encode_upper(ephemeral_public.as_bytes()),
        recipient_public: hex::encode_upper(recipient.as_bytes()),
        nonce: BASE64.encode(nonce),
        payload: seal(&keys.request, &nonce, &aad, metadata)?,
    };
    Ok((StoredOutgoing { ephemeral_secret: ephemeral.secret_hex(), wire: wire.clone() }, wire))
}

pub fn open_request(identity: &Identity, request_id: &str, wire: &SealedRequestWire)
    -> Result<(Vec<u8>, Credentials), FriendCryptoError> {
    let (recipient, ephemeral, nonce, aad) = parse_request(request_id, wire)?;
    if recipient.as_bytes() != PublicKey::from(&identity.secret).as_bytes() {
        return Err(FriendCryptoError::BindingMismatch);
    }
    let keys = derive_keys(&identity.secret, &ephemeral, &aad)?;
    let plaintext = open(&keys.request, &nonce, &aad, &wire.payload, MAX_METADATA_BYTES + 16)?;
    let credentials = credentials(request_id, &keys, &aad, &wire.payload)?;
    Ok((plaintext, credentials))
}

/// Derive exactly the original sender credentials after restart or own-device sync.
pub fn restore_outgoing(request_id: &str, outgoing: &StoredOutgoing) -> Result<Credentials, FriendCryptoError> {
    let identity = Identity::from_secret_hex(&outgoing.ephemeral_secret)?;
    let (recipient, ephemeral, nonce, aad) = parse_request(request_id, &outgoing.wire)?;
    if ephemeral.as_bytes() != PublicKey::from(&identity.secret).as_bytes() {
        return Err(FriendCryptoError::BindingMismatch);
    }
    let keys = derive_keys(&identity.secret, &recipient, &aad)?;
    // A corrupted persisted envelope must not yield usable approval credentials.
    open(&keys.request, &nonce, &aad, &outgoing.wire.payload, MAX_METADATA_BYTES + 16)?;
    credentials(request_id, &keys, &aad, &outgoing.wire.payload)
}

/// The caller must emit Approved only after a successful explicit-accept transaction.
pub fn create_control(credentials: &Credentials, kind: ControlKind) -> Result<SealedControlWire, FriendCryptoError> {
    let mut nonce = [0u8; 12];
    OsRng.fill_bytes(&mut nonce);
    let (key, aad) = control_context(credentials, kind, &nonce)?;
    Ok(SealedControlWire {
        v: VERSION, request_id: credentials.request_id.clone(), binding: credentials.binding.clone(), kind,
        nonce: BASE64.encode(nonce), payload: seal(&key, &nonce, &aad, CONTROL_PLAINTEXT)?,
    })
}

pub fn open_control(credentials: &Credentials, wire: &SealedControlWire) -> Result<ControlKind, FriendCryptoError> {
    if wire.v != VERSION { return Err(FriendCryptoError::UnsupportedVersion(wire.v)); }
    if wire.request_id != credentials.request_id || wire.binding != credentials.binding { return Err(FriendCryptoError::BindingMismatch); }
    let nonce = decode_nonce(&wire.nonce)?;
    let (key, aad) = control_context(credentials, wire.kind, &nonce)?;
    let plaintext = open(&key, &nonce, &aad, &wire.payload, CONTROL_PLAINTEXT.len() + 16)?;
    if plaintext != CONTROL_PLAINTEXT { return Err(FriendCryptoError::AuthenticationFailed); }
    Ok(wire.kind)
}

fn decode_hex32(raw: &str) -> Result<[u8; 32], FriendCryptoError> {
    if raw.len() != 64 { return Err(FriendCryptoError::InvalidEncoding); }
    let mut bytes = [0u8; 32];
    hex::decode_to_slice(raw, &mut bytes).map_err(|_| FriendCryptoError::InvalidEncoding)?;
    Ok(bytes)
}

fn checked_public(bytes: [u8; 32]) -> Result<PublicKey, FriendCryptoError> {
    // Generated keys use canonical u-coordinate encodings. Reject alternative
    // encodings, so distinct inline addresses never alias the same public key.
    let mut prime = [0xffu8; 32];
    prime[0] = 0xed;
    prime[31] = 0x7f;
    if bytes.iter().rev().cmp(prime.iter().rev()) != std::cmp::Ordering::Less {
        return Err(FriendCryptoError::InvalidPublicKey);
    }
    let public = PublicKey::from(bytes);
    // The probe is public fixed material; its only purpose is rejecting low-order
    // addresses even during syntax validation. Real exchanges check again below.
    if !StaticSecret::from([0x42u8; 32]).diffie_hellman(&public).was_contributory() {
        return Err(FriendCryptoError::InvalidPublicKey);
    }
    Ok(public)
}

fn validate_request_id(request_id: &str) -> Result<(), FriendCryptoError> {
    if request_id.is_empty() || request_id.len() > 64 || !request_id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return Err(FriendCryptoError::InvalidRequestId);
    }
    Ok(())
}

fn append_field(output: &mut Vec<u8>, field: &[u8]) {
    output.extend_from_slice(&(field.len() as u32).to_be_bytes());
    output.extend_from_slice(field);
}

fn request_aad(request_id: &str, recipient: &[u8; 32], ephemeral: &[u8; 32], nonce: &[u8; 12]) -> Result<Vec<u8>, FriendCryptoError> {
    validate_request_id(request_id)?;
    let mut aad = REQUEST_DOMAIN.to_vec();
    aad.push(VERSION);
    append_field(&mut aad, request_id.as_bytes());
    aad.extend_from_slice(recipient);
    aad.extend_from_slice(ephemeral);
    aad.extend_from_slice(nonce);
    Ok(aad)
}

fn parse_request(request_id: &str, wire: &SealedRequestWire) -> Result<(PublicKey, PublicKey, [u8; 12], Vec<u8>), FriendCryptoError> {
    if wire.v != VERSION { return Err(FriendCryptoError::UnsupportedVersion(wire.v)); }
    let recipient = checked_public(decode_hex32(&wire.recipient_public)?)?;
    let ephemeral = checked_public(decode_hex32(&wire.sender_ephemeral_public)?)?;
    let nonce = decode_nonce(&wire.nonce)?;
    let aad = request_aad(request_id, recipient.as_bytes(), ephemeral.as_bytes(), &nonce)?;
    Ok((recipient, ephemeral, nonce, aad))
}

fn derive_keys(secret: &StaticSecret, public: &PublicKey, aad: &[u8]) -> Result<KeyMaterial, FriendCryptoError> {
    let shared = secret.diffie_hellman(public);
    if !shared.was_contributory() { return Err(FriendCryptoError::InvalidPublicKey); }
    let hk = Hkdf::<Sha256>::new(Some(KDF_SALT), shared.as_bytes());
    let mut keys = KeyMaterial { request: [0; 32], room: [0; 32], control: [0; 32] };
    for (label, output) in [
        (b"request-encryption".as_slice(), &mut keys.request),
        (b"pair-room".as_slice(), &mut keys.room),
        (b"request-control".as_slice(), &mut keys.control),
    ] {
        let mut info = Vec::new();
        append_field(&mut info, label);
        append_field(&mut info, aad);
        hk.expand(&info, output).map_err(|_| FriendCryptoError::KeyDerivation)?;
    }
    Ok(keys)
}

fn credentials(request_id: &str, keys: &KeyMaterial, aad: &[u8], payload: &str) -> Result<Credentials, FriendCryptoError> {
    let ciphertext = decode_ciphertext(payload, MAX_METADATA_BYTES + 16)?;
    let mut hash = Sha256::new();
    hash.update(b"DearPing:friend-request:transcript:v2");
    hash.update(aad);
    hash.update((ciphertext.len() as u64).to_be_bytes());
    hash.update(ciphertext);
    Ok(Credentials {
        request_id: request_id.to_string(), binding: hex::encode_upper(hash.finalize()),
        room_secret: format!("DP-SEC2-{}", hex::encode_upper(keys.room)), control_secret: hex::encode_upper(keys.control),
    })
}

fn control_context(credentials: &Credentials, kind: ControlKind, nonce: &[u8; 12]) -> Result<([u8; 32], Vec<u8>), FriendCryptoError> {
    validate_request_id(&credentials.request_id)?;
    let binding = decode_hex32(&credentials.binding)?;
    let secret = decode_hex32(&credentials.control_secret)?;
    let mut aad = CONTROL_DOMAIN.to_vec();
    aad.push(VERSION);
    append_field(&mut aad, credentials.request_id.as_bytes());
    aad.extend_from_slice(&binding);
    aad.push(kind.tag());
    aad.extend_from_slice(nonce);
    let hk = Hkdf::<Sha256>::new(Some(&binding), &secret);
    let mut key = [0u8; 32];
    let mut info = b"DearPing:friend-control:key:v2".to_vec();
    info.push(kind.tag());
    hk.expand(&info, &mut key).map_err(|_| FriendCryptoError::KeyDerivation)?;
    Ok((key, aad))
}

fn decode_nonce(raw: &str) -> Result<[u8; 12], FriendCryptoError> {
    if raw.len() != 16 { return Err(FriendCryptoError::InvalidEncoding); }
    let bytes = BASE64.decode(raw).map_err(|_| FriendCryptoError::InvalidEncoding)?;
    bytes.try_into().map_err(|_| FriendCryptoError::InvalidEncoding)
}

fn decode_ciphertext(raw: &str, max_bytes: usize) -> Result<Vec<u8>, FriendCryptoError> {
    if raw.len() > ((max_bytes + 2) / 3) * 4 { return Err(FriendCryptoError::RequestTooLarge); }
    let bytes = BASE64.decode(raw).map_err(|_| FriendCryptoError::InvalidEncoding)?;
    if bytes.len() < 16 || bytes.len() > max_bytes { return Err(FriendCryptoError::InvalidEncoding); }
    Ok(bytes)
}

fn seal(key: &[u8; 32], nonce: &[u8; 12], aad: &[u8], plaintext: &[u8]) -> Result<String, FriendCryptoError> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| FriendCryptoError::EncryptionFailed)?;
    let ciphertext = cipher.encrypt(Nonce::from_slice(nonce), Payload { msg: plaintext, aad }).map_err(|_| FriendCryptoError::EncryptionFailed)?;
    Ok(BASE64.encode(ciphertext))
}

fn open(key: &[u8; 32], nonce: &[u8; 12], aad: &[u8], payload: &str, max_bytes: usize) -> Result<Vec<u8>, FriendCryptoError> {
    let ciphertext = decode_ciphertext(payload, max_bytes)?;
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| FriendCryptoError::AuthenticationFailed)?;
    cipher.decrypt(Nonce::from_slice(nonce), Payload { msg: &ciphertext, aad }).map_err(|_| FriendCryptoError::AuthenticationFailed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_public_key_codes_restore_and_normalize_without_legacy_downgrade() {
        let identity = Identity::generate();
        assert_eq!(identity.friend_code().len(), 69);
        let pasted = format!(" \n{} \t", identity.friend_code().to_lowercase().replace('-', " - "));
        assert_eq!(normalize_friend_code(&pasted), Some(identity.friend_code()));
        assert_eq!(Identity::from_secret_hex(&identity.secret_hex()).unwrap().friend_code(), identity.friend_code());
        for code in ["DPF-A7K9-M2QX-8R4V".to_string(), format!("DPF2-{}", "00".repeat(32)), format!("DPF2-{}", "FF".repeat(32)), format!("DPF2-{}", "G".repeat(64))] {
            assert!(normalize_friend_code(&code).is_none());
        }
    }

    #[test]
    fn receiver_and_restored_sender_agree_on_separate_private_credentials() {
        let identity = Identity::generate();
        let (outgoing, wire) = create_request(&identity.friend_code(), "request-1", b"private metadata").unwrap();
        let (metadata, receiver) = open_request(&identity, "request-1", &wire).unwrap();
        let restored: StoredOutgoing = serde_json::from_slice(&serde_json::to_vec(&outgoing).unwrap()).unwrap();
        let sender = restore_outgoing("request-1", &restored).unwrap();
        assert_eq!(metadata, b"private metadata");
        assert_eq!(sender, receiver);
        assert_ne!(sender.control_secret, sender.room_secret.trim_start_matches("DP-SEC2-"));
        let public_json = serde_json::to_string(&wire).unwrap();
        assert!(!public_json.contains(&sender.control_secret));
        assert!(!public_json.contains(&sender.room_secret));
        assert!(!public_json.contains("private metadata"));
        let second = create_request(&identity.friend_code(), "request-1", b"private metadata").unwrap();
        assert_ne!(wire, second.1);
        assert_ne!(sender.room_secret, restore_outgoing("request-1", &second.0).unwrap().room_secret);
    }

    #[test]
    fn request_rejects_wrong_recipient_topic_key_nonce_version_and_ciphertext() {
        let identity = Identity::generate();
        let other = Identity::generate();
        let (outgoing, wire) = create_request(&identity.friend_code(), "request-1", b"metadata").unwrap();
        assert!(open_request(&other, "request-1", &wire).is_err());
        assert!(open_request(&identity, "request-2", &wire).is_err());
        assert!(create_request("DPF-A7K9-M2QX-8R4V", "request-1", b"metadata").is_err());
        assert!(create_request(&identity.friend_code(), "bad/topic", b"metadata").is_err());
        let mut changed = wire.clone(); changed.recipient_public = other.public_key_hex();
        assert!(open_request(&identity, "request-1", &changed).is_err());
        changed = wire.clone(); changed.sender_ephemeral_public = other.public_key_hex();
        assert!(open_request(&identity, "request-1", &changed).is_err());
        changed = wire.clone(); changed.sender_ephemeral_public = "00".repeat(32);
        assert!(open_request(&identity, "request-1", &changed).is_err());
        changed = wire.clone(); changed.v = 1;
        assert!(open_request(&identity, "request-1", &changed).is_err());
        changed = wire.clone(); changed.nonce = BASE64.encode([0u8; 12]);
        assert!(open_request(&identity, "request-1", &changed).is_err());
        changed = wire.clone(); let mut payload = BASE64.decode(&changed.payload).unwrap(); payload[0] ^= 1; changed.payload = BASE64.encode(payload);
        assert!(open_request(&identity, "request-1", &changed).is_err());
        let mut corrupt = outgoing.clone(); corrupt.wire = changed;
        assert!(restore_outgoing("request-1", &corrupt).is_err());
        corrupt = outgoing; corrupt.ephemeral_secret = other.secret_hex();
        assert!(restore_outgoing("request-1", &corrupt).is_err());
    }

    #[test]
    fn approval_and_withdrawal_require_the_exact_original_private_transcript() {
        let identity = Identity::generate();
        let (outgoing, wire) = create_request(&identity.friend_code(), "request-1", b"metadata").unwrap();
        let (_, receiver) = open_request(&identity, "request-1", &wire).unwrap();
        let sender = restore_outgoing("request-1", &outgoing).unwrap();
        let (unrelated, _) = create_request(&identity.friend_code(), "request-1", b"metadata").unwrap();
        let unrelated = restore_outgoing("request-1", &unrelated).unwrap();
        for kind in [ControlKind::Approved, ControlKind::Withdrawn] {
            let control = create_control(&receiver, kind).unwrap();
            assert_eq!(open_control(&sender, &control).unwrap(), kind);
            assert!(open_control(&unrelated, &control).is_err());
            let mut changed = control.clone(); changed.kind = if kind == ControlKind::Approved { ControlKind::Withdrawn } else { ControlKind::Approved };
            assert!(open_control(&sender, &changed).is_err());
            changed = control.clone(); changed.request_id = "request-2".into();
            assert!(open_control(&sender, &changed).is_err());
            changed = control.clone(); changed.binding = "00".repeat(32);
            assert!(open_control(&sender, &changed).is_err());
            changed = control.clone(); changed.v = 1;
            assert!(open_control(&sender, &changed).is_err());
            changed = control.clone(); changed.nonce = "!".repeat(16);
            assert!(open_control(&sender, &changed).is_err());
            changed = control; let mut payload = BASE64.decode(&changed.payload).unwrap(); payload[0] ^= 1; changed.payload = BASE64.encode(payload);
            assert!(open_control(&sender, &changed).is_err());
        }
        // Receiver credentials remain sufficient after identity reset and persistence.
        let persisted: Credentials = serde_json::from_slice(&serde_json::to_vec(&receiver).unwrap()).unwrap();
        let approval = create_control(&persisted, ControlKind::Approved).unwrap();
        assert_eq!(open_control(&sender, &approval).unwrap(), ControlKind::Approved);
    }

    #[test]
    fn malformed_and_oversized_inputs_fail_before_decryption() {
        let identity = Identity::generate();
        assert!(create_request(&identity.friend_code(), "request-1", &vec![0; MAX_METADATA_BYTES + 1]).is_err());
        let (_, wire) = create_request(&identity.friend_code(), "request-1", b"metadata").unwrap();
        for nonce in [String::new(), "A".repeat(15), "A".repeat(17), "!".repeat(16)] {
            let mut changed = wire.clone(); changed.nonce = nonce;
            assert!(open_request(&identity, "request-1", &changed).is_err());
        }
        for payload in [String::new(), "!".into(), "AAAA".into(), "A".repeat(((MAX_METADATA_BYTES + 18) / 3) * 4 + 4)] {
            let mut changed = wire.clone(); changed.payload = payload;
            assert!(open_request(&identity, "request-1", &changed).is_err());
        }
    }
}
