use std::fmt;

use rsa::pkcs1::DecodeRsaPrivateKey;
use rsa::pkcs1v15::{Signature, SigningKey, VerifyingKey};
use rsa::pkcs8::{DecodePrivateKey, DecodePublicKey};
use rsa::signature::{SignatureEncoding, Signer, Verifier};
use sha2::Sha256;

use super::hud::serverbound::{ChatAck, ChatCommandSigned, ChatMessage, ChatSessionUpdate};
use super::hud::{
    ArgumentSignature, LastSeenUpdate, MAX_ARGUMENT_SIGNATURES, MAX_CHAT_KEY_BYTES,
    MAX_CHAT_MESSAGE_CHARS, PackedSignature, SIGNATURE_LEN,
};
use crate::codec::MAX_STRING_CHARS;
use crate::error::{Error, Result};

pub const LAST_SEEN_CAPACITY: usize = 20;
pub const SIGNATURE_CACHE_CAPACITY: usize = 128;
/// The real client says it has seen the messages after 65 of them (`seen_control` in
/// `scenarios/1.21.11-network`).
pub const DEFAULT_ACK_THRESHOLD: usize = 65;

#[derive(Clone, Copy)]
struct TrackedEntry {
    signature: [u8; SIGNATURE_LEN],
    pending: bool,
}

pub fn compute_last_seen_checksum(signatures: &[[u8; SIGNATURE_LEN]]) -> u8 {
    let mut hash = 1i32;
    for sig in signatures {
        let mut sig_hash = 1i32;
        for &byte in sig {
            sig_hash = sig_hash
                .wrapping_mul(31)
                .wrapping_add(i32::from(byte as i8));
        }
        hash = hash.wrapping_mul(31).wrapping_add(sig_hash);
    }
    let checksum = hash as u8;
    if checksum == 0 { 1 } else { checksum }
}

#[derive(Clone)]
pub struct LastSeenTracker {
    tracked: [Option<TrackedEntry>; LAST_SEEN_CAPACITY],
    tail: usize,
    offset: usize,
    last_tracked: Option<[u8; SIGNATURE_LEN]>,
}

impl Default for LastSeenTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl LastSeenTracker {
    pub fn new() -> Self {
        Self {
            tracked: [None; LAST_SEEN_CAPACITY],
            tail: 0,
            offset: 0,
            last_tracked: None,
        }
    }

    pub fn add_pending(&mut self, signature: [u8; SIGNATURE_LEN], accepted: bool) -> bool {
        if self.last_tracked.as_ref() == Some(&signature) {
            return false;
        }
        self.last_tracked = Some(signature);
        self.tracked[self.tail] = accepted.then_some(TrackedEntry {
            signature,
            pending: true,
        });
        self.tail = (self.tail + 1) % LAST_SEEN_CAPACITY;
        self.offset = self.offset.saturating_add(1);
        true
    }

    pub fn ignore_pending(&mut self, signature: &[u8; SIGNATURE_LEN]) {
        for slot in &mut self.tracked {
            if let Some(entry) = slot
                && entry.pending
                && entry.signature == *signature
            {
                *slot = None;
            }
        }
    }

    pub fn pending_offset(&self) -> usize {
        self.offset
    }

    pub fn needs_ack(&self) -> bool {
        self.offset >= DEFAULT_ACK_THRESHOLD
    }

    pub fn take_ack(&mut self) -> Option<ChatAck> {
        if !self.needs_ack() {
            return None;
        }
        self.flush_ack()
    }

    pub fn flush_ack(&mut self) -> Option<ChatAck> {
        if self.offset == 0 {
            return None;
        }
        let offset = self.offset.min(i32::MAX as usize) as i32;
        self.commit_update();
        Some(ChatAck { offset })
    }

    pub fn preview_update(&self) -> (LastSeenUpdate, Vec<[u8; SIGNATURE_LEN]>) {
        let mut acknowledged = [0u8; 3];
        let mut signatures = Vec::new();
        for i in 0..LAST_SEEN_CAPACITY {
            let idx = (self.tail + i) % LAST_SEEN_CAPACITY;
            if let Some(entry) = &self.tracked[idx] {
                acknowledged[i / 8] |= 1 << (i % 8);
                signatures.push(entry.signature);
            }
        }
        let checksum = compute_last_seen_checksum(&signatures);
        let update = LastSeenUpdate {
            offset: self.offset.min(i32::MAX as usize) as i32,
            acknowledged,
            checksum,
        };
        (update, signatures)
    }

    pub fn commit_update(&mut self) {
        for entry in self.tracked.iter_mut().flatten() {
            entry.pending = false;
        }
        self.offset = 0;
    }

    pub fn build_update(&mut self) -> (LastSeenUpdate, Vec<[u8; SIGNATURE_LEN]>) {
        let result = self.preview_update();
        self.commit_update();
        result
    }

    pub fn reset(&mut self) {
        self.tracked = [None; LAST_SEEN_CAPACITY];
        self.tail = 0;
        self.offset = 0;
        self.last_tracked = None;
    }
}

#[derive(Clone, Default)]
pub struct SignatureCache {
    entries: Vec<[u8; SIGNATURE_LEN]>,
}

impl SignatureCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, signature: [u8; SIGNATURE_LEN]) {
        if let Some(pos) = self.entries.iter().position(|s| s == &signature) {
            self.entries.remove(pos);
        }
        self.entries.insert(0, signature);
        self.entries.truncate(SIGNATURE_CACHE_CAPACITY);
    }

    pub fn push_message(
        &mut self,
        previous: &[PackedSignature],
        signature: Option<&[u8; SIGNATURE_LEN]>,
    ) {
        let mut batch: Vec<[u8; SIGNATURE_LEN]> = Vec::with_capacity(previous.len() + 1);
        if let Some(sig) = signature {
            batch.push(*sig);
        }
        for prev in previous.iter().rev() {
            if let Some(sig) = self.resolve(prev)
                && !batch.contains(&sig)
            {
                batch.push(sig);
            }
        }
        if batch.is_empty() {
            return;
        }
        let displaced = std::mem::replace(&mut self.entries, batch);
        for sig in displaced {
            if !self.entries.contains(&sig) {
                self.entries.push(sig);
            }
        }
        self.entries.truncate(SIGNATURE_CACHE_CAPACITY);
    }

    pub fn resolve(&self, packed: &PackedSignature) -> Option<[u8; SIGNATURE_LEN]> {
        match packed {
            PackedSignature::Full(sig) => Some(**sig),
            PackedSignature::Id(id) => usize::try_from(*id)
                .ok()
                .and_then(|idx| self.entries.get(idx).copied()),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

pub fn build_signing_payload(
    sender: u128,
    session_id: u128,
    message_index: i32,
    salt: i64,
    timestamp_ms: i64,
    message: &str,
    last_seen: &[[u8; SIGNATURE_LEN]],
) -> Result<Vec<u8>> {
    if message_index < 0 {
        return Err(Error::NegativeLength(i64::from(message_index)));
    }
    let char_count = message.chars().count();
    if char_count > MAX_CHAT_MESSAGE_CHARS {
        return Err(Error::StringTooLong {
            len: char_count,
            max: MAX_CHAT_MESSAGE_CHARS,
        });
    }
    if last_seen.len() > MAX_PREVIOUS_MESSAGES_LIMIT {
        return Err(Error::TooManyEntries {
            len: last_seen.len(),
            max: MAX_PREVIOUS_MESSAGES_LIMIT,
        });
    }
    let message_byte_len = i32::try_from(message.len()).map_err(|_| Error::StringTooLong {
        len: message.len(),
        max: i32::MAX as usize,
    })?;
    let last_seen_len = last_seen.len() as i32;
    let timestamp_secs = timestamp_ms.div_euclid(1000);

    let mut out = Vec::with_capacity(64 + message.len() + last_seen.len() * SIGNATURE_LEN);
    out.extend_from_slice(&1i32.to_be_bytes());
    out.extend_from_slice(&sender.to_be_bytes());
    out.extend_from_slice(&session_id.to_be_bytes());
    out.extend_from_slice(&message_index.to_be_bytes());
    out.extend_from_slice(&salt.to_be_bytes());
    out.extend_from_slice(&timestamp_secs.to_be_bytes());
    out.extend_from_slice(&message_byte_len.to_be_bytes());
    out.extend_from_slice(message.as_bytes());
    out.extend_from_slice(&last_seen_len.to_be_bytes());
    for sig in last_seen {
        out.extend_from_slice(sig);
    }
    Ok(out)
}

const MAX_PREVIOUS_MESSAGES_LIMIT: usize = super::hud::MAX_PREVIOUS_MESSAGES;

#[allow(clippy::too_many_arguments)]
pub fn verify_chat_signature(
    public_key_der: &[u8],
    sender: u128,
    session_id: u128,
    message_index: i32,
    salt: i64,
    timestamp_ms: i64,
    message: &str,
    last_seen: &[[u8; SIGNATURE_LEN]],
    signature: &[u8; SIGNATURE_LEN],
) -> Result<bool> {
    let public_key =
        rsa::PublicKey::from_public_key_der(public_key_der).map_err(|_| Error::InvalidPublicKey)?;
    let verifying_key = VerifyingKey::<Sha256>::new(public_key);
    let payload = build_signing_payload(
        sender,
        session_id,
        message_index,
        salt,
        timestamp_ms,
        message,
        last_seen,
    )?;
    let Ok(sig) = Signature::try_from(signature.as_slice()) else {
        return Ok(false);
    };
    Ok(verifying_key.verify(&payload, &sig).is_ok())
}

#[derive(Clone, PartialEq, Eq)]
pub struct ChatKeys {
    pub private_key_der: Vec<u8>,
    pub public_key_der: Vec<u8>,
    pub key_signature: Vec<u8>,
    pub expires_at_ms: i64,
}

impl fmt::Debug for ChatKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChatKeys")
            .field("private_key_len", &self.private_key_der.len())
            .field("public_key_len", &self.public_key_der.len())
            .field("key_signature_len", &self.key_signature.len())
            .field("expires_at_ms", &self.expires_at_ms)
            .finish()
    }
}

impl ChatKeys {
    pub fn is_expired_at(&self, now_ms: i64) -> bool {
        now_ms >= self.expires_at_ms
    }

    pub fn signer(&self, sender: u128) -> Result<ChatSigner> {
        ChatSigner::new(
            sender,
            ChatSigner::random_session_id()?,
            &self.private_key_der,
            self.public_key_der.clone(),
            self.key_signature.clone(),
            self.expires_at_ms,
        )
    }
}

pub struct ChatSigner {
    sender: u128,
    session_id: u128,
    message_index: i32,
    signing_key: SigningKey<Sha256>,
    public_key_der: Vec<u8>,
    key_signature: Vec<u8>,
    expires_at_ms: i64,
}

impl fmt::Debug for ChatSigner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChatSigner")
            .field("sender", &self.sender)
            .field("session_id", &self.session_id)
            .field("message_index", &self.message_index)
            .field("expires_at_ms", &self.expires_at_ms)
            .field("public_key_len", &self.public_key_der.len())
            .finish_non_exhaustive()
    }
}

impl ChatSigner {
    pub fn new(
        sender: u128,
        session_id: u128,
        private_key_der: &[u8],
        public_key_der: Vec<u8>,
        key_signature: Vec<u8>,
        expires_at_ms: i64,
    ) -> Result<Self> {
        if public_key_der.is_empty() || public_key_der.len() > MAX_CHAT_KEY_BYTES {
            return Err(Error::InvalidPublicKey);
        }
        rsa::PublicKey::from_public_key_der(&public_key_der)
            .map_err(|_| Error::InvalidPublicKey)?;
        if key_signature.is_empty() || key_signature.len() > MAX_CHAT_KEY_BYTES {
            return Err(Error::ArrayTooLong {
                len: key_signature.len(),
                max: MAX_CHAT_KEY_BYTES,
            });
        }
        let private_key = rsa::PrivateKey::from_pkcs8_der(private_key_der)
            .or_else(|_| rsa::PrivateKey::from_pkcs1_der(private_key_der))
            .map_err(|_| Error::InvalidPrivateKey)?;

        Ok(Self {
            sender,
            session_id,
            message_index: 0,
            signing_key: SigningKey::<Sha256>::new(private_key),
            public_key_der,
            key_signature,
            expires_at_ms,
        })
    }

    pub fn random_session_id() -> Result<u128> {
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes).map_err(|_| Error::Random)?;
        bytes[6] = (bytes[6] & 0x0f) | 0x40;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        Ok(u128::from_be_bytes(bytes))
    }

    /// The same keys for a new chat session: its own id, and the messages count from 0 again.
    pub fn renewed(self) -> Result<Self> {
        Ok(Self {
            session_id: Self::random_session_id()?,
            message_index: 0,
            ..self
        })
    }

    pub fn random_salt() -> Result<i64> {
        let mut bytes = [0u8; 8];
        getrandom::fill(&mut bytes).map_err(|_| Error::Random)?;
        Ok(i64::from_be_bytes(bytes))
    }

    pub fn sender(&self) -> u128 {
        self.sender
    }

    pub fn session_id(&self) -> u128 {
        self.session_id
    }

    pub fn message_index(&self) -> i32 {
        self.message_index
    }

    pub fn expires_at_ms(&self) -> i64 {
        self.expires_at_ms
    }

    pub fn is_expired_at(&self, now_ms: i64) -> bool {
        now_ms >= self.expires_at_ms
    }

    pub fn session_update_packet(&self) -> ChatSessionUpdate {
        ChatSessionUpdate {
            session_id: self.session_id,
            expires_at: self.expires_at_ms,
            public_key: self.public_key_der.clone(),
            key_signature: self.key_signature.clone(),
        }
    }

    fn sign_payload(&self, payload: &[u8]) -> Result<Box<[u8; SIGNATURE_LEN]>> {
        let sig = self
            .signing_key
            .try_sign(payload)
            .map_err(|_| Error::ChatSigning)?;
        let raw = sig.to_bytes();
        let fixed: [u8; SIGNATURE_LEN] = raw.as_ref().try_into().map_err(|_| Error::ChatSigning)?;
        Ok(Box::new(fixed))
    }

    pub fn sign_message(
        &mut self,
        message: &str,
        timestamp_ms: i64,
        salt: i64,
        last_seen: &mut LastSeenTracker,
    ) -> Result<ChatMessage> {
        let next_index = self
            .message_index
            .checked_add(1)
            .ok_or(Error::ChatSigning)?;
        let (update, last_seen_sigs) = last_seen.preview_update();
        let payload = build_signing_payload(
            self.sender,
            self.session_id,
            self.message_index,
            salt,
            timestamp_ms,
            message,
            &last_seen_sigs,
        )?;
        let signature = self.sign_payload(&payload)?;
        self.message_index = next_index;
        last_seen.commit_update();
        Ok(ChatMessage {
            message: message.to_string(),
            timestamp: timestamp_ms,
            salt,
            signature: Some(signature),
            last_seen: update,
        })
    }

    pub fn sign_command(
        &mut self,
        command: &str,
        signed_args: &[(&str, &str)],
        timestamp_ms: i64,
        salt: i64,
        last_seen: &mut LastSeenTracker,
    ) -> Result<ChatCommandSigned> {
        let cmd_chars = command.chars().count();
        if cmd_chars > MAX_CHAT_MESSAGE_CHARS {
            return Err(Error::StringTooLong {
                len: cmd_chars,
                max: MAX_CHAT_MESSAGE_CHARS,
            });
        }
        if signed_args.len() > MAX_ARGUMENT_SIGNATURES {
            return Err(Error::TooManyEntries {
                len: signed_args.len(),
                max: MAX_ARGUMENT_SIGNATURES,
            });
        }
        let arg_count = i32::try_from(signed_args.len()).map_err(|_| Error::ChatSigning)?;
        let next_index = self
            .message_index
            .checked_add(arg_count)
            .ok_or(Error::ChatSigning)?;

        let (update, last_seen_sigs) = last_seen.preview_update();
        let mut argument_signatures = Vec::with_capacity(signed_args.len());
        for (offset, (name, value)) in signed_args.iter().enumerate() {
            let name_chars = name.chars().count();
            if name_chars > MAX_STRING_CHARS {
                return Err(Error::StringTooLong {
                    len: name_chars,
                    max: MAX_STRING_CHARS,
                });
            }
            let payload = build_signing_payload(
                self.sender,
                self.session_id,
                self.message_index + offset as i32,
                salt,
                timestamp_ms,
                value,
                &last_seen_sigs,
            )?;
            let signature = self.sign_payload(&payload)?;
            argument_signatures.push(ArgumentSignature {
                name: (*name).to_string(),
                signature,
            });
        }

        self.message_index = next_index;
        last_seen.commit_update();
        Ok(ChatCommandSigned {
            command: command.to_string(),
            timestamp: timestamp_ms,
            salt,
            argument_signatures,
            last_seen: update,
        })
    }
}

#[cfg(test)]
mod tests {
    use rsa::pkcs8::{EncodePrivateKey, EncodePublicKey};

    use super::*;
    use crate::packet::Packet;

    fn test_keypair(bits: usize) -> (Vec<u8>, Vec<u8>) {
        let private = rsa::PrivateKey::new(&mut getrandom::SysRng, bits).unwrap();
        let private_der = private.to_pkcs8_der().unwrap().as_bytes().to_vec();
        let public_der = private
            .to_public_key()
            .to_public_key_der()
            .unwrap()
            .to_vec();
        (private_der, public_der)
    }

    fn sig_with(fill: u8, tag: u8) -> [u8; SIGNATURE_LEN] {
        let mut sig = [fill; SIGNATURE_LEN];
        sig[0] = tag;
        sig
    }

    #[test]
    fn checksum_handles_empty_signed_bytes_and_zero_fallback() {
        assert_eq!(compute_last_seen_checksum(&[]), 1);

        let high_byte_sig = sig_with(0x80, 0xff);
        assert_eq!(compute_last_seen_checksum(&[high_byte_sig]), {
            let mut sig_hash = 1i32;
            for &b in &high_byte_sig {
                sig_hash = sig_hash.wrapping_mul(31).wrapping_add(i32::from(b as i8));
            }
            let raw = 31i32.wrapping_add(sig_hash) as u8;
            if raw == 0 { 1 } else { raw }
        });

        // Find a 2-byte difference on top of a zero signature that hits raw low byte == 0 -> fallback 1.
        let mut zero_trigger = None;
        'outer: for a in 0u8..=255 {
            for b in 0u8..=255 {
                let mut sig = [0u8; SIGNATURE_LEN];
                sig[SIGNATURE_LEN - 2] = a;
                sig[SIGNATURE_LEN - 1] = b;
                let mut sig_hash = 1i32;
                for &x in &sig {
                    sig_hash = sig_hash.wrapping_mul(31).wrapping_add(i32::from(x as i8));
                }
                if (31i32.wrapping_add(sig_hash) as u8) == 0 {
                    zero_trigger = Some(sig);
                    break 'outer;
                }
            }
        }
        let sig = zero_trigger.unwrap();
        assert_eq!(compute_last_seen_checksum(&[sig]), 1);
    }

    #[test]
    fn last_seen_tracker_ring_bitset_dedup_ignore_and_ack() {
        let mut tracker = LastSeenTracker::new();
        let (empty, empty_sigs) = tracker.preview_update();
        assert_eq!(empty.offset, 0);
        assert_eq!(empty.acknowledged, [0, 0, 0]);
        assert_eq!(empty.checksum, 1);
        assert!(empty_sigs.is_empty());

        let sig1 = sig_with(1, 1);
        assert!(tracker.add_pending(sig1, true));
        assert!(!tracker.add_pending(sig1, true));
        assert_eq!(tracker.pending_offset(), 1);

        let sig2 = sig_with(2, 2);
        assert!(tracker.add_pending(sig2, false));
        assert_eq!(tracker.pending_offset(), 2);

        let (update, sigs) = tracker.preview_update();
        assert_eq!(update.offset, 2);
        // tail == 2 -> index 18 wraps to slot 0 (occupied), index 19 wraps to slot 1 (ignored).
        assert_eq!(update.acknowledged, [0, 0, 1 << (18 - 16)]);
        assert_eq!(sigs, vec![sig1]);

        tracker.ignore_pending(&sig1);
        let (after_ignore, after_sigs) = tracker.preview_update();
        assert_eq!(after_ignore.offset, 2);
        assert_eq!(after_ignore.acknowledged, [0, 0, 0]);
        assert!(after_sigs.is_empty());

        // Fill all 20 slots cleanly and wrap around past 65 messages.
        tracker.reset();
        for i in 0..DEFAULT_ACK_THRESHOLD {
            let s = sig_with((i as u8).wrapping_add(10), i as u8);
            assert!(tracker.add_pending(s, true));
            if i + 1 < DEFAULT_ACK_THRESHOLD {
                assert!(!tracker.needs_ack());
                assert_eq!(tracker.take_ack(), None);
            }
        }
        assert!(tracker.needs_ack());
        let (full_update, full_sigs) = tracker.preview_update();
        assert_eq!(full_update.offset, DEFAULT_ACK_THRESHOLD as i32);
        assert_eq!(full_update.acknowledged, [0xff, 0xff, 0x0f]);
        assert_eq!(full_sigs.len(), LAST_SEEN_CAPACITY);
        assert_eq!(
            tracker.take_ack(),
            Some(ChatAck {
                offset: DEFAULT_ACK_THRESHOLD as i32
            })
        );
        assert_eq!(tracker.pending_offset(), 0);
        assert!(!tracker.needs_ack());
    }

    #[test]
    fn signature_cache_dedups_prepends_evicts_and_resolves() {
        let mut cache = SignatureCache::new();
        let mut sigs = Vec::new();
        for i in 0..=SIGNATURE_CACHE_CAPACITY {
            let sig = sig_with((i & 0xff) as u8, (i >> 8) as u8);
            cache.push(sig);
            sigs.push(sig);
        }
        assert_eq!(cache.len(), SIGNATURE_CACHE_CAPACITY);
        assert_eq!(
            cache.resolve(&PackedSignature::Id(0)),
            Some(sigs[SIGNATURE_CACHE_CAPACITY])
        );
        // Oldest entry (sigs[0]) was evicted.
        assert_eq!(
            cache.resolve(&PackedSignature::Id((SIGNATURE_CACHE_CAPACITY - 1) as i32)),
            Some(sigs[1])
        );
        assert_eq!(
            cache.resolve(&PackedSignature::Id(SIGNATURE_CACHE_CAPACITY as i32)),
            None
        );

        // Re-pushing an older signature moves it to index 0 without growing.
        cache.push(sigs[1]);
        assert_eq!(cache.len(), SIGNATURE_CACHE_CAPACITY);
        assert_eq!(cache.resolve(&PackedSignature::Id(0)), Some(sigs[1]));

        cache.clear();
        assert!(cache.is_empty());
    }

    #[test]
    fn push_message_repositions_cached_ids_newest_first() {
        let mut cache = SignatureCache::new();
        let (a, b, x, d) = (
            sig_with(1, 0),
            sig_with(2, 0),
            sig_with(3, 0),
            sig_with(4, 0),
        );
        cache.push(b);
        cache.push(a);
        cache.push(x);
        cache.push_message(&[PackedSignature::Id(1), PackedSignature::Id(2)], Some(&d));
        let order: Vec<_> = (0..4)
            .map(|i| cache.resolve(&PackedSignature::Id(i)))
            .collect();
        assert_eq!(order, vec![Some(d), Some(b), Some(a), Some(x)]);
        assert_eq!(cache.len(), 4);
    }

    #[test]
    fn push_message_interleaved_senders_keep_displaced_order() {
        let mut cache = SignatureCache::new();
        let sigs: Vec<_> = (1..=6).map(|i| sig_with(i, 0)).collect();
        cache.push_message(&[], Some(&sigs[0]));
        cache.push_message(&[], Some(&sigs[1]));
        cache.push_message(
            &[
                PackedSignature::Id(1),
                PackedSignature::Full(Box::new(sigs[4])),
            ],
            Some(&sigs[2]),
        );
        let order: Vec<_> = (0..5)
            .map(|i| cache.resolve(&PackedSignature::Id(i)))
            .collect();
        assert_eq!(
            order,
            vec![
                Some(sigs[2]),
                Some(sigs[4]),
                Some(sigs[0]),
                Some(sigs[1]),
                None
            ]
        );
    }

    #[test]
    fn push_message_evicts_oldest_when_full() {
        let mut cache = SignatureCache::new();
        let sigs: Vec<_> = (0..SIGNATURE_CACHE_CAPACITY)
            .map(|i| sig_with((i & 0xff) as u8, (i >> 8) as u8))
            .collect();
        for sig in &sigs {
            cache.push(*sig);
        }
        let fresh = sig_with(0xee, 0xee);
        cache.push_message(&[PackedSignature::Id(5)], Some(&fresh));
        assert_eq!(cache.len(), SIGNATURE_CACHE_CAPACITY);
        assert_eq!(cache.resolve(&PackedSignature::Id(0)), Some(fresh));
        assert_eq!(
            cache.resolve(&PackedSignature::Id(1)),
            Some(sigs[SIGNATURE_CACHE_CAPACITY - 1 - 5])
        );
        assert_eq!(
            cache.resolve(&PackedSignature::Id(2)),
            Some(sigs[SIGNATURE_CACHE_CAPACITY - 1])
        );
        assert_eq!(
            cache.resolve(&PackedSignature::Id((SIGNATURE_CACHE_CAPACITY - 1) as i32)),
            Some(sigs[1])
        );
    }

    /// The bytes that get signed for a chat message, laid out as the wiki's Minecraft protocol page
    /// describes them (version 1, sender, session, index, salt, seconds, byte length and text, last
    /// seen count and signatures), for fixed inputs: a known-answer test of the payload.
    #[test]
    fn the_signed_payload_has_the_documented_layout() {
        let payload =
            build_signing_payload(1, 2, 3, 4, 5_999, "h\u{e9}", &[[9u8; SIGNATURE_LEN]]).unwrap();
        let mut expected = Vec::new();
        expected.extend(1i32.to_be_bytes());
        expected.extend(1u128.to_be_bytes());
        expected.extend(2u128.to_be_bytes());
        expected.extend(3i32.to_be_bytes());
        expected.extend(4i64.to_be_bytes());
        expected.extend(5i64.to_be_bytes());
        expected.extend(3i32.to_be_bytes());
        expected.extend("h\u{e9}".as_bytes());
        expected.extend(1i32.to_be_bytes());
        expected.extend([9u8; SIGNATURE_LEN]);
        assert_eq!(payload, expected);
        assert!(build_signing_payload(1, 2, -1, 4, 0, "x", &[]).is_err());
    }

    /// The two packets a signed player sends, byte by byte as the wiki's chat page lays them
    /// out (Chat Session Update, Chat Message), signed with a key made for the test; the
    /// signature is checked against a payload written out by hand.
    #[test]
    fn the_signed_chat_packets_have_the_wiki_wire_layout() {
        let (private_der, public_der) = test_keypair(2048);
        let sender = 0x0102_0304_0506_0708_090a_0b0c_0d0e_0f10_u128;
        let session_id = 0x1112_1314_1516_4718_a91a_1b1c_1d1e_1f20_u128;
        let key_sig = vec![0x42; 256];
        let mut signer = ChatSigner::new(
            sender,
            session_id,
            &private_der,
            public_der.clone(),
            key_sig.clone(),
            1_700_000_000_000,
        )
        .unwrap();
        // Chat Session Update: session uuid, expiry (epoch ms), key length and bytes, key
        // signature length and bytes.
        let mut update = Vec::new();
        signer
            .session_update_packet()
            .encode_body(&mut update)
            .unwrap();
        let mut expected = Vec::new();
        expected.extend(session_id.to_be_bytes());
        expected.extend(1_700_000_000_000i64.to_be_bytes());
        expected.extend([
            0x80 | (public_der.len() & 0x7f) as u8,
            (public_der.len() >> 7) as u8,
        ]);
        expected.extend(&public_der);
        expected.extend([0x80, 0x02]);
        expected.extend(&key_sig);
        assert_eq!(update, expected);

        // Chat Message: text, timestamp (epoch ms), salt, signature flag and 256 bytes,
        // message count offset, 20 bit acknowledged set in 3 bytes, checksum.
        let mut tracker = LastSeenTracker::new();
        let seen = sig_with(7, 3);
        assert!(tracker.add_pending(seen, true));
        let message = signer
            .sign_message("hi", 1_700_000_005_000, 77, &mut tracker)
            .unwrap();
        let mut wire = Vec::new();
        message.encode_body(&mut wire).unwrap();
        let signature = message.signature.as_deref().unwrap();
        let mut head = Vec::new();
        head.extend([2u8, b'h', b'i']);
        head.extend(1_700_000_005_000i64.to_be_bytes());
        head.extend(77i64.to_be_bytes());
        head.push(1);
        head.extend(signature);
        assert_eq!(&wire[..head.len()], &head[..]);
        let tail = &wire[head.len()..];
        assert_eq!(tail.len(), 1 + 3 + 1, "offset, three bytes, checksum");
        assert_eq!(
            tail[0], 1,
            "one message seen since the last acknowledgement"
        );
        // The window of 20 runs oldest to newest, so the one seen message is its last bit, 19
        // (byte 2, bit 3 of the little-endian bit set).
        assert_eq!(
            tail[1..4],
            [0, 0, 0b0000_1000],
            "the seen message is bit 19"
        );
        // The signed bytes, written by hand: version 1, both uuids, message index 0, salt,
        // epoch seconds, text length and text, the number of messages seen and each signature.
        let mut payload = Vec::new();
        payload.extend(1i32.to_be_bytes());
        payload.extend(sender.to_be_bytes());
        payload.extend(session_id.to_be_bytes());
        payload.extend(0i32.to_be_bytes());
        payload.extend(77i64.to_be_bytes());
        payload.extend(1_700_000_005i64.to_be_bytes());
        payload.extend(2i32.to_be_bytes());
        payload.extend(b"hi");
        payload.extend(1i32.to_be_bytes());
        payload.extend(seen);
        let public = rsa::PublicKey::from_public_key_der(&public_der).unwrap();
        let sig = Signature::try_from(signature.as_slice()).unwrap();
        assert!(
            VerifyingKey::<Sha256>::new(public)
                .verify(&payload, &sig)
                .is_ok()
        );
    }

    #[test]
    fn signer_signs_messages_commands_and_verifies_roundtrip() {
        let (private_der, public_der) = test_keypair(2048);
        let sender = 0x069a_79f4_44e9_4726_a5be_fca9_0e38_aaf5_u128;
        let session_id = ChatSigner::random_session_id().unwrap();
        assert_eq!((session_id >> 76) & 0xf, 4);
        assert_eq!((session_id >> 62) & 0x3, 2);

        let key_sig = vec![0x42; 256];
        let mut signer = ChatSigner::new(
            sender,
            session_id,
            &private_der,
            public_der.clone(),
            key_sig.clone(),
            1_700_000_000_000,
        )
        .unwrap();

        let debug = format!("{signer:?}");
        assert!(debug.contains("ChatSigner"), "{debug}");
        assert!(!debug.contains("signing_key"), "{debug}");

        let update_pkt = signer.session_update_packet();
        assert_eq!(update_pkt.session_id, session_id);
        assert_eq!(update_pkt.expires_at, 1_700_000_000_000);
        assert_eq!(update_pkt.public_key, public_der);
        assert_eq!(update_pkt.key_signature, key_sig);
        let mut wire = Vec::new();
        update_pkt.encode_body(&mut wire).unwrap();
        assert_eq!(
            ChatSessionUpdate::decode_body(&mut &wire[..]).unwrap(),
            update_pkt
        );

        let mut tracker = LastSeenTracker::new();
        let peer_sig = sig_with(9, 1);
        assert!(tracker.add_pending(peer_sig, true));

        let salt1 = ChatSigner::random_salt().unwrap();
        let ts1 = 1_700_000_001_999;
        let msg1 = signer
            .sign_message("hello world", ts1, salt1, &mut tracker)
            .unwrap();
        assert_eq!(signer.message_index(), 1);
        assert_eq!(tracker.pending_offset(), 0);
        let sig1 = msg1.signature.as_deref().unwrap();
        assert!(
            verify_chat_signature(
                &public_der,
                sender,
                session_id,
                0,
                salt1,
                ts1,
                "hello world",
                &[peer_sig],
                sig1,
            )
            .unwrap()
        );
        assert!(
            !verify_chat_signature(
                &public_der,
                sender,
                session_id,
                0,
                salt1,
                ts1,
                "tampered",
                &[peer_sig],
                sig1,
            )
            .unwrap()
        );
        wire.clear();
        msg1.encode_body(&mut wire).unwrap();
        assert_eq!(ChatMessage::decode_body(&mut &wire[..]).unwrap(), msg1);

        // Second message uses incremented index and committed last_seen.
        let msg2 = signer
            .sign_message("second", 1_700_000_002_000, 77, &mut tracker)
            .unwrap();
        assert_eq!(signer.message_index(), 2);
        assert!(
            verify_chat_signature(
                &public_der,
                sender,
                session_id,
                1,
                77,
                1_700_000_002_000,
                "second",
                &[peer_sig],
                msg2.signature.as_deref().unwrap(),
            )
            .unwrap()
        );

        // Unsigned command (0 args) keeps index at 2.
        let cmd0 = signer
            .sign_command("help", &[], 1_700_000_003_000, 88, &mut tracker)
            .unwrap();
        assert_eq!(signer.message_index(), 2);
        assert!(cmd0.argument_signatures.is_empty());

        // Command with 1 arg advances index to 3.
        let cmd1 = signer
            .sign_command(
                "say hi",
                &[("message", "hi")],
                1_700_000_004_000,
                89,
                &mut tracker,
            )
            .unwrap();
        assert_eq!(signer.message_index(), 3);
        assert_eq!(cmd1.argument_signatures.len(), 1);
        assert!(
            verify_chat_signature(
                &public_der,
                sender,
                session_id,
                2,
                89,
                1_700_000_004_000,
                "hi",
                &[peer_sig],
                &cmd1.argument_signatures[0].signature,
            )
            .unwrap()
        );

        // Command with 2 args uses indices 3 and 4, advancing index to 5.
        let cmd2 = signer
            .sign_command(
                "msg steve hey there",
                &[("targets", "steve"), ("message", "hey there")],
                1_700_000_005_000,
                90,
                &mut tracker,
            )
            .unwrap();
        assert_eq!(signer.message_index(), 5);
        assert_eq!(cmd2.argument_signatures.len(), 2);
        assert!(
            verify_chat_signature(
                &public_der,
                sender,
                session_id,
                3,
                90,
                1_700_000_005_000,
                "steve",
                &[peer_sig],
                &cmd2.argument_signatures[0].signature,
            )
            .unwrap()
        );
        assert!(
            verify_chat_signature(
                &public_der,
                sender,
                session_id,
                4,
                90,
                1_700_000_005_000,
                "hey there",
                &[peer_sig],
                &cmd2.argument_signatures[1].signature,
            )
            .unwrap()
        );
        wire.clear();
        cmd2.encode_body(&mut wire).unwrap();
        assert_eq!(
            ChatCommandSigned::decode_body(&mut &wire[..]).unwrap(),
            cmd2
        );
    }

    #[test]
    fn signer_rejects_invalid_keys_and_is_atomic_on_error() {
        let (private_der, public_der) = test_keypair(2048);
        let session_id = 1u128;

        assert!(matches!(
            ChatSigner::new(1, session_id, &[1, 2, 3], public_der.clone(), vec![1], 0),
            Err(Error::InvalidPrivateKey)
        ));
        assert!(matches!(
            ChatSigner::new(1, session_id, &private_der, vec![1, 2, 3], vec![1], 0),
            Err(Error::InvalidPublicKey)
        ));

        // 1024-bit key produces a 128-byte signature which must fail the 256-byte chat signature check.
        let (weak_priv, weak_pub) = test_keypair(1024);
        let mut weak_signer =
            ChatSigner::new(1, session_id, &weak_priv, weak_pub, vec![1], 0).unwrap();
        let mut tracker = LastSeenTracker::new();
        tracker.add_pending(sig_with(3, 1), true);
        assert!(matches!(
            weak_signer.sign_message("hello", 1000, 1, &mut tracker),
            Err(Error::ChatSigning)
        ));
        assert_eq!(weak_signer.message_index(), 0);
        assert_eq!(tracker.pending_offset(), 1);

        // Overlong message leaves signer index and tracker untouched.
        let mut signer =
            ChatSigner::new(1, session_id, &private_der, public_der, vec![1], 0).unwrap();
        let too_long = "a".repeat(MAX_CHAT_MESSAGE_CHARS + 1);
        assert!(matches!(
            signer.sign_message(&too_long, 1000, 1, &mut tracker),
            Err(Error::StringTooLong { .. })
        ));
        assert_eq!(signer.message_index(), 0);
        assert_eq!(tracker.pending_offset(), 1);
    }
}
