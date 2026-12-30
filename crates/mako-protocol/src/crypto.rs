use std::io::{self, BufReader, Read, Write};

use aes::Aes128;
use aes::cipher::{BlockCipherEncrypt, KeyIvInit};
use rsa::pkcs8::{DecodePublicKey, EncodePublicKey};
use sha1::{Digest, Sha1};

use crate::error::{Error, Result};
use crate::packet::EncryptionResponse;

pub const SECRET_LEN: usize = 16;

const DECRYPT_BATCH: usize = 120;
const DECRYPT_LANES: usize = 8;

type Encryptor = cfb8::Encryptor<Aes128>;

pub fn shared_secret() -> Result<[u8; SECRET_LEN]> {
    let mut secret = [0; SECRET_LEN];
    getrandom::fill(&mut secret).map_err(|_| Error::Random)?;
    Ok(secret)
}

pub fn server_hash(server_id: &str, shared_secret: &[u8], public_key: &[u8]) -> String {
    let mut sha = Sha1::new();
    let latin1: Vec<u8> = server_id
        .chars()
        .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
        .collect();
    sha.update(&latin1);
    sha.update(shared_secret);
    sha.update(public_key);
    let digest: [u8; 20] = sha.finalize().into();
    signed_hex(digest)
}

fn signed_hex(mut digest: [u8; 20]) -> String {
    let negative = digest[0] & 0x80 != 0;
    if negative {
        let mut carry = true;
        for byte in digest.iter_mut().rev() {
            let (value, overflow) = (!*byte).overflowing_add(u8::from(carry));
            *byte = value;
            carry = carry && overflow;
        }
    }
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    let trimmed = hex.trim_start_matches('0');
    let digits = if trimmed.is_empty() { "0" } else { trimmed };
    if negative {
        format!("-{digits}")
    } else {
        digits.to_string()
    }
}

pub fn encrypt_for_server(public_key: &[u8], data: &[u8]) -> Result<Vec<u8>> {
    let key =
        rsa::PublicKey::from_public_key_der(public_key).map_err(|_| Error::InvalidPublicKey)?;
    key.pkcs1v15_encrypt(data).map_err(|_| Error::Encryption)
}

pub const VERIFY_TOKEN_LEN: usize = 4;
/// As long as the key of the real 1.21.11 host (`1.21.11-lan-guests`).
const HOST_KEY_BITS: usize = 1024;

/// The key pair of a host, made anew for every world it opens. Guests encrypt their answer to the
/// Encryption Request with the public half.
pub struct HostKey {
    private: rsa::PrivateKey,
    public: Vec<u8>,
}

impl HostKey {
    pub fn generate() -> Result<Self> {
        let private = rsa::PrivateKey::new(&mut getrandom::SysRng, HOST_KEY_BITS)
            .map_err(|_| Error::Random)?;
        let public = private
            .to_public_key()
            .to_public_key_der()
            .map_err(|_| Error::InvalidPublicKey)?
            .into_vec();
        Ok(Self { private, public })
    }

    /// The public half as it goes into the Encryption Request.
    pub fn public(&self) -> &[u8] {
        &self.public
    }

    /// The shared secret of a guest's answer, if the guest gave back the token it was sent. Data that
    /// was not encrypted for this key decrypts to noise, so it fails at the same comparison.
    pub fn open_response(
        &self,
        response: &EncryptionResponse,
        token: &[u8; VERIFY_TOKEN_LEN],
    ) -> Result<[u8; SECRET_LEN]> {
        let open = |data: &[u8]| {
            let opened = self.private.pkcs1v15_decrypt(data);
            opened.map_err(|_| Error::Encryption)
        };
        let returned = open(&response.verify_token)?;
        let secret = open(&response.shared_secret)?;
        if !same_bytes(&returned, token) {
            return Err(Error::Encryption);
        }
        secret.try_into().map_err(|_| Error::Encryption)
    }
}

pub fn verify_token() -> Result<[u8; VERIFY_TOKEN_LEN]> {
    let mut token = [0; VERIFY_TOKEN_LEN];
    getrandom::fill(&mut token).map_err(|_| Error::Random)?;
    Ok(token)
}

/// Takes as long for a wrong first byte as for a wrong last one.
fn same_bytes(a: &[u8], b: &[u8]) -> bool {
    let differences = a.iter().zip(b).fold(0, |found, (a, b)| found | (a ^ b));
    a.len() == b.len() && std::hint::black_box(differences) == 0
}

/// AES-128 in CFB8 mode, decrypting many bytes at once. Every byte needs its own AES block, but
/// the block only depends on the 16 encrypted bytes before it, which are all known up front, so
/// the blocks go through the cipher in batches instead of one after the other.
pub(crate) struct Decryptor {
    cipher: Aes128,
    iv: [u8; SECRET_LEN],
    blocks: [aes::Block; DECRYPT_BATCH],
}

impl Decryptor {
    pub(crate) fn new(secret: &[u8; SECRET_LEN]) -> Self {
        Self {
            cipher: <Aes128 as aes::cipher::KeyInit>::new(secret.into()),
            iv: *secret,
            blocks: [aes::Block::default(); DECRYPT_BATCH],
        }
    }

    pub(crate) fn decrypt(&mut self, data: &mut [u8]) {
        let mut encrypted = [0u8; SECRET_LEN + DECRYPT_BATCH];
        for chunk in data.chunks_mut(DECRYPT_BATCH) {
            let len = chunk.len();
            encrypted[..SECRET_LEN].copy_from_slice(&self.iv);
            encrypted[SECRET_LEN..SECRET_LEN + len].copy_from_slice(chunk);
            let before = encrypted[..SECRET_LEN + len - 1].windows(SECRET_LEN);
            for (block, before) in self.blocks.iter_mut().zip(before) {
                block.copy_from_slice(before);
            }
            let used = len.next_multiple_of(DECRYPT_LANES);
            self.cipher.encrypt_blocks(&mut self.blocks[..used]);
            for (byte, block) in chunk.iter_mut().zip(&self.blocks) {
                *byte ^= block[0];
            }
            self.iv.copy_from_slice(&encrypted[len..len + SECRET_LEN]);
        }
    }
}

pub struct CipherReader<R> {
    inner: R,
    cipher: Option<Decryptor>,
}

impl<R> CipherReader<R> {
    pub fn new(inner: R) -> Self {
        Self {
            inner,
            cipher: None,
        }
    }

    pub fn enable(&mut self, secret: &[u8; SECRET_LEN]) {
        self.cipher = Some(Decryptor::new(secret));
    }

    pub fn is_encrypted(&self) -> bool {
        self.cipher.is_some()
    }

    pub fn get_mut(&mut self) -> &mut R {
        &mut self.inner
    }
}

impl<R> CipherReader<BufReader<R>> {
    /// Splits into the stream, the bytes that were read from it but not handed out yet (already
    /// decrypted) and the cipher for the bytes that follow.
    pub(crate) fn into_parts(self) -> (R, Vec<u8>, Option<Decryptor>) {
        let mut cipher = self.cipher;
        let mut pending = self.inner.buffer().to_vec();
        if let Some(cipher) = &mut cipher {
            cipher.decrypt(&mut pending);
        }
        (self.inner.into_inner(), pending, cipher)
    }
}

impl<R: Read> Read for CipherReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(buf)?;
        if let Some(cipher) = &mut self.cipher {
            cipher.decrypt(&mut buf[..read]);
        }
        Ok(read)
    }
}

pub struct CipherWriter<W> {
    inner: W,
    cipher: Option<Encryptor>,
    scratch: Vec<u8>,
}

impl<W> CipherWriter<W> {
    pub fn new(inner: W) -> Self {
        Self {
            inner,
            cipher: None,
            scratch: Vec::new(),
        }
    }

    pub fn enable(&mut self, secret: &[u8; SECRET_LEN]) {
        self.cipher = Some(Encryptor::new(secret.into(), secret.into()));
    }

    pub fn get_ref(&self) -> &W {
        &self.inner
    }
}

impl<W: Write> Write for CipherWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let Some(cipher) = &mut self.cipher else {
            return self.inner.write(buf);
        };
        self.scratch.clear();
        self.scratch.extend_from_slice(buf);
        cipher.encrypt(&mut self.scratch);
        self.inner.write_all(&self.scratch)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digest_of(name: &str) -> String {
        let digest: [u8; 20] = Sha1::digest(name.as_bytes()).into();
        signed_hex(digest)
    }

    #[test]
    fn signed_hex_digest_matches_public_examples() {
        assert_eq!(
            digest_of("Notch"),
            "4ed1f46bbe04bc756bcb17c0c7ce3e4632f06a48"
        );
        assert_eq!(
            digest_of("jeb_"),
            "-7c9d5b0044c130109a5d7b5fb5c317c02b4e28c1"
        );
        assert_eq!(
            digest_of("simon"),
            "88e16a1019277b15d58faf0541e11910eb756f6"
        );
    }

    #[test]
    fn server_hash_concatenates_id_secret_and_key() {
        assert_eq!(server_hash("Not", b"c", b"h"), digest_of("Notch"));
        assert_eq!(server_hash("", b"", b"simon"), digest_of("simon"));
        assert_eq!(signed_hex([0; 20]), "0");
    }

    fn hex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn cfb8_matches_the_nist_vector_across_split_writes_and_reads() {
        let key: [u8; 16] = hex("2b7e151628aed2a6abf7158809cf4f3c").try_into().unwrap();
        let iv: [u8; 16] = hex("000102030405060708090a0b0c0d0e0f").try_into().unwrap();
        let plain = hex("6bc1bee22e409f96e93d7e117393172aae2d");
        let cipher = hex("3b79424c9c0dd436bace9e0ed4586a4f32b9");
        let mut encrypted = plain.clone();
        Encryptor::new(&key.into(), &iv.into()).encrypt(&mut encrypted);
        assert_eq!(encrypted, cipher);

        let secret = [7u8; SECRET_LEN];
        let mut writer = CipherWriter::new(Vec::new());
        writer.write_all(b"plain ").unwrap();
        writer.enable(&secret);
        writer.write_all(b"hello ").unwrap();
        writer.write_all(b"world").unwrap();
        let wire = writer.inner.clone();
        assert_eq!(&wire[..6], b"plain ");
        assert_ne!(&wire[6..], b"hello world");

        let mut reader = CipherReader::new(&wire[..]);
        let mut head = [0u8; 6];
        reader.read_exact(&mut head).unwrap();
        assert_eq!(&head, b"plain ");
        reader.enable(&secret);
        assert!(reader.is_encrypted());
        let mut rest = Vec::new();
        for _ in 0..11 {
            let mut byte = [0u8; 1];
            reader.read_exact(&mut byte).unwrap();
            rest.push(byte[0]);
        }
        assert_eq!(rest, b"hello world");
    }

    #[test]
    fn batched_decryption_matches_the_reference_cipher_for_any_split() {
        let secret = [0x5au8; SECRET_LEN];
        let plain: Vec<u8> = (0..1000u32).map(|i| (i * 37 % 251) as u8).collect();
        let mut wire = plain.clone();
        Encryptor::new(&secret.into(), &secret.into()).encrypt(&mut wire);
        let mut reference = wire.clone();
        cfb8::Decryptor::<Aes128>::new(&secret.into(), &secret.into()).decrypt(&mut reference);
        assert_eq!(reference, plain);

        for step in [1, 7, 8, 15, 16, 17, 119, 120, 121, 500, 1000] {
            let mut data = wire.clone();
            let mut decryptor = Decryptor::new(&secret);
            for part in data.chunks_mut(step) {
                decryptor.decrypt(part);
            }
            assert_eq!(data, plain, "split into {step} byte parts");
        }
        Decryptor::new(&secret).decrypt(&mut []);
    }

    #[test]
    fn a_split_reader_hands_over_buffered_bytes_and_the_cipher_state() {
        let secret = [9u8; SECRET_LEN];
        let mut wire = b"first second third".to_vec();
        Encryptor::new(&secret.into(), &secret.into()).encrypt(&mut wire);
        let mut reader = CipherReader::new(BufReader::with_capacity(13, &wire[..]));
        reader.enable(&secret);
        let mut first = [0u8; 6];
        reader.read_exact(&mut first).unwrap();
        assert_eq!(&first, b"first ");
        let (mut rest, pending, cipher) = reader.into_parts();
        assert_eq!(pending, b"second ");
        let mut third = Vec::new();
        rest.read_to_end(&mut third).unwrap();
        cipher.unwrap().decrypt(&mut third);
        assert_eq!(third, b"third");
    }

    #[test]
    fn rsa_encryption_decrypts_with_the_server_key() {
        let private = rsa::PrivateKey::new(&mut getrandom::SysRng, 1024).unwrap();
        let der = private.to_public_key().to_public_key_der().unwrap();
        let secret = [3u8; SECRET_LEN];
        let encrypted = encrypt_for_server(der.as_bytes(), &secret).unwrap();
        assert_eq!(encrypted.len(), 128);
        assert_eq!(private.pkcs1v15_decrypt(&encrypted).unwrap(), secret);
        let again = encrypt_for_server(der.as_bytes(), &secret).unwrap();
        assert_ne!(encrypted, again);
    }

    #[test]
    fn a_host_reads_the_answer_of_its_guest_and_nothing_else() {
        let key = HostKey::generate().unwrap();
        let (secret, token) = (shared_secret().unwrap(), verify_token().unwrap());
        let answer = |secret: &[u8], token: &[u8]| EncryptionResponse {
            shared_secret: encrypt_for_server(key.public(), secret).unwrap(),
            verify_token: encrypt_for_server(key.public(), token).unwrap(),
        };
        let right = answer(&secret, &token);
        assert_eq!(key.open_response(&right, &token).unwrap(), secret);

        let other_key = HostKey::generate().unwrap();
        assert_ne!(other_key.public(), key.public());
        assert!(other_key.open_response(&right, &token).is_err());
        let mut other_token = token;
        other_token[3] ^= 1;
        for wrong in [
            answer(&secret, &other_token),
            answer(&secret, &token[..3]),
            answer(&secret, &[]),
            answer(&secret[..8], &token),
            answer(&[7; 32], &token),
            answer(&[], &token),
            EncryptionResponse {
                shared_secret: vec![0xff; right.shared_secret.len()],
                verify_token: right.verify_token.clone(),
            },
            EncryptionResponse {
                shared_secret: right.shared_secret.clone(),
                verify_token: Vec::new(),
            },
            EncryptionResponse {
                shared_secret: vec![1; 1024],
                verify_token: vec![1; 1024],
            },
        ] {
            assert!(matches!(
                key.open_response(&wrong, &token),
                Err(Error::Encryption)
            ));
        }
    }

    #[test]
    fn invalid_or_weak_keys_are_rejected() {
        assert!(matches!(
            encrypt_for_server(&[1, 2, 3], b"x"),
            Err(Error::InvalidPublicKey)
        ));
        assert!(matches!(
            encrypt_for_server(&[], b"x"),
            Err(Error::InvalidPublicKey)
        ));
        let private = rsa::PrivateKey::new(&mut getrandom::SysRng, 1024).unwrap();
        let der = private.to_public_key().to_public_key_der().unwrap();
        assert!(matches!(
            encrypt_for_server(der.as_bytes(), &[0; 200]),
            Err(Error::Encryption)
        ));
        let mut truncated = der.as_bytes().to_vec();
        truncated.truncate(truncated.len() / 2);
        assert!(matches!(
            encrypt_for_server(&truncated, b"x"),
            Err(Error::InvalidPublicKey)
        ));
    }

    #[test]
    fn shared_secrets_are_random() {
        assert_ne!(shared_secret().unwrap(), shared_secret().unwrap());
    }
}
