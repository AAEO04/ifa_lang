//! # Ìrẹtẹ̀ Domain (1101)
//!
//! The Presser - Cryptography and Compression
//!
//! Uses ring for audited crypto primitives and zstd for compression.

use crate::impl_odu_domain;
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use ifa_types::error::{IfaError, IfaResult};
use ring::rand::SecureRandom;
use ring::signature::KeyPair;
use ring::{aead, digest, hmac, pbkdf2, rand as ring_rand, signature};

/// Ìrẹtẹ̀ - The Presser (Crypto/Compression)
pub struct Irete {
    esu: crate::esu::Esu,
}

impl_odu_domain!(Irete, "Ìrẹtẹ̀", "1101", "The Presser - Crypto/Compression");

impl Irete {
    /// Create new Irete instance
    pub fn new(esu: crate::esu::Esu) -> Self {
        Irete { esu }
    }

    // =========================================================================
    // HASHING
    // =========================================================================

    /// SHA-256 hash (ẹ̀rí)
    pub fn sha256(&self, data: &[u8]) -> IfaResult<Vec<u8>> {
        self.esu
            .enforce_crossroads(&crate::sandbox_shim::Ofun::Crypto, "Irete.sha256")?;
        let result = digest::digest(&digest::SHA256, data);
        Ok(result.as_ref().to_vec())
    }

    /// SHA-256 as hex string
    pub fn sha256_hex(&self, data: &[u8]) -> IfaResult<String> {
        let hash = self.sha256(data)?;
        Ok(hash.iter().map(|b| format!("{:02x}", b)).collect())
    }

    /// SHA-512 hash
    pub fn sha512(&self, data: &[u8]) -> IfaResult<Vec<u8>> {
        self.esu
            .enforce_crossroads(&crate::sandbox_shim::Ofun::Crypto, "Irete.sha512")?;
        let result = digest::digest(&digest::SHA512, data);
        Ok(result.as_ref().to_vec())
    }

    /// HMAC-SHA256
    pub fn hmac_sha256(&self, key: &[u8], data: &[u8]) -> IfaResult<Vec<u8>> {
        self.esu
            .enforce_crossroads(&crate::sandbox_shim::Ofun::Crypto, "Irete.hmac_sha256")?;
        let key = hmac::Key::new(hmac::HMAC_SHA256, key);
        let tag = hmac::sign(&key, data);
        Ok(tag.as_ref().to_vec())
    }

    /// Verify HMAC
    pub fn hmac_verify(&self, key: &[u8], data: &[u8], signature: &[u8]) -> IfaResult<bool> {
        self.esu
            .enforce_crossroads(&crate::sandbox_shim::Ofun::Crypto, "Irete.hmac_verify")?;
        let key = hmac::Key::new(hmac::HMAC_SHA256, key);
        Ok(hmac::verify(&key, data, signature).is_ok())
    }

    /// Derive a 32-byte key / password hash with PBKDF2-HMAC-SHA256 (`kdf` / `pbkdf2_hash`)
    pub fn pbkdf2_hash(&self, password: &[u8], salt: &[u8], iterations: u32) -> IfaResult<Vec<u8>> {
        self.esu
            .enforce_crossroads(&crate::sandbox_shim::Ofun::Crypto, "Irete.pbkdf2_hash")?;
        let nonzero_iters = std::num::NonZeroU32::new(iterations).ok_or_else(|| {
            IfaError::ArgumentError("Irete.pbkdf2_hash: iterations must be >= 1".into())
        })?;
        let mut out = vec![0u8; 32];
        pbkdf2::derive(
            pbkdf2::PBKDF2_HMAC_SHA256,
            nonzero_iters,
            salt,
            password,
            &mut out,
        );
        Ok(out)
    }

    /// Constant-time verify a PBKDF2-HMAC-SHA256 derived key (`kdf_verify` / `pbkdf2_verify`)
    pub fn pbkdf2_verify(
        &self,
        password: &[u8],
        salt: &[u8],
        iterations: u32,
        expected: &[u8],
    ) -> IfaResult<bool> {
        self.esu
            .enforce_crossroads(&crate::sandbox_shim::Ofun::Crypto, "Irete.pbkdf2_verify")?;
        let nonzero_iters = std::num::NonZeroU32::new(iterations).ok_or_else(|| {
            IfaError::ArgumentError("Irete.pbkdf2_verify: iterations must be >= 1".into())
        })?;
        Ok(pbkdf2::verify(
            pbkdf2::PBKDF2_HMAC_SHA256,
            nonzero_iters,
            salt,
            password,
            expected,
        )
        .is_ok())
    }

    // =========================================================================
    // SYMMETRIC ENCRYPTION (ChaCha20-Poly1305)
    // =========================================================================

    /// Encrypt data using ChaCha20-Poly1305 (di_pa)
    pub fn chacha20_encrypt(&self, key: &[u8], nonce: &[u8], data: &[u8]) -> IfaResult<Vec<u8>> {
        self.esu
            .enforce_crossroads(&crate::sandbox_shim::Ofun::Crypto, "Irete.chacha20_encrypt")?;
        let unbound_key = aead::UnboundKey::new(&aead::CHACHA20_POLY1305, key)
            .map_err(|_| IfaError::Custom("Invalid ChaCha20 key length".into()))?;
        let less_safe_key = aead::LessSafeKey::new(unbound_key);
        let nonce_obj = aead::Nonce::try_assume_unique_for_key(nonce).map_err(|_| {
            IfaError::Custom("Invalid ChaCha20 nonce length (must be 12 bytes)".into())
        })?;

        let mut in_out = data.to_vec();
        less_safe_key
            .seal_in_place_append_tag(nonce_obj, aead::Aad::empty(), &mut in_out)
            .map_err(|e| IfaError::Custom(format!("Encryption failed: {}", e)))?;

        Ok(in_out)
    }

    /// Decrypt data using ChaCha20-Poly1305 (tu_pa)
    pub fn chacha20_decrypt(
        &self,
        key: &[u8],
        nonce: &[u8],
        encrypted_data: &[u8],
    ) -> IfaResult<Vec<u8>> {
        self.esu
            .enforce_crossroads(&crate::sandbox_shim::Ofun::Crypto, "Irete.chacha20_decrypt")?;
        let unbound_key = aead::UnboundKey::new(&aead::CHACHA20_POLY1305, key)
            .map_err(|_| IfaError::Custom("Invalid ChaCha20 key length".into()))?;
        let less_safe_key = aead::LessSafeKey::new(unbound_key);
        let nonce_obj = aead::Nonce::try_assume_unique_for_key(nonce).map_err(|_| {
            IfaError::Custom("Invalid ChaCha20 nonce length (must be 12 bytes)".into())
        })?;

        let mut in_out = encrypted_data.to_vec();
        let decrypted_data = less_safe_key
            .open_in_place(nonce_obj, aead::Aad::empty(), &mut in_out)
            .map_err(|e| IfaError::Custom(format!("Decryption failed (auth error): {}", e)))?;

        Ok(decrypted_data.to_vec())
    }

    // =========================================================================
    // ASYMMETRIC CRYPTOGRAPHY (Ed25519)
    // =========================================================================

    /// Generate Ed25519 Keypair (Private PKCS#8 bytes, Public bytes)
    pub fn ed25519_generate(&self) -> IfaResult<(Vec<u8>, Vec<u8>)> {
        self.esu
            .enforce_crossroads(&crate::sandbox_shim::Ofun::Crypto, "Irete.ed25519_generate")?;
        let rng = ring_rand::SystemRandom::new();
        let pkcs8_bytes = signature::Ed25519KeyPair::generate_pkcs8(&rng)
            .map_err(|_| IfaError::Custom("Key generation failed".into()))?;
        let key_pair = signature::Ed25519KeyPair::from_pkcs8(pkcs8_bytes.as_ref())
            .map_err(|_| IfaError::Custom("Failed to format keypair".into()))?;

        Ok((
            pkcs8_bytes.as_ref().to_vec(),
            key_pair.public_key().as_ref().to_vec(),
        ))
    }

    /// Sign data with Ed25519 (fi_o)
    pub fn ed25519_sign(&self, private_pkcs8: &[u8], message: &[u8]) -> IfaResult<Vec<u8>> {
        self.esu
            .enforce_crossroads(&crate::sandbox_shim::Ofun::Crypto, "Irete.ed25519_sign")?;
        let key_pair = signature::Ed25519KeyPair::from_pkcs8(private_pkcs8)
            .map_err(|_| IfaError::Custom("Invalid private key format".into()))?;
        let sig = key_pair.sign(message);
        Ok(sig.as_ref().to_vec())
    }

    /// Verify Ed25519 Signature (yewo_fo)
    pub fn ed25519_verify(
        &self,
        public_key: &[u8],
        message: &[u8],
        signature: &[u8],
    ) -> IfaResult<bool> {
        self.esu
            .enforce_crossroads(&crate::sandbox_shim::Ofun::Crypto, "Irete.ed25519_verify")?;
        let unparsed_pub = signature::UnparsedPublicKey::new(&signature::ED25519, public_key);
        Ok(unparsed_pub.verify(message, signature).is_ok())
    }

    // =========================================================================
    // RANDOM (Cryptographic)
    // =========================================================================

    /// Generate secure random bytes
    pub fn random_bytes(&self, count: usize) -> IfaResult<Vec<u8>> {
        self.esu
            .enforce_crossroads(&crate::sandbox_shim::Ofun::Crypto, "Irete.random_bytes")?;
        let rng = ring_rand::SystemRandom::new();
        let mut bytes = vec![0u8; count];
        rng.fill(&mut bytes)
            .map_err(|_| IfaError::Custom("Random generation failed".to_string()))?;
        Ok(bytes)
    }

    // =========================================================================
    // ENCODING
    // =========================================================================

    /// Base64 encode
    pub fn base64_encode(&self, data: &[u8]) -> IfaResult<String> {
        self.esu
            .enforce_crossroads(&crate::sandbox_shim::Ofun::Crypto, "Irete.base64_encode")?;
        Ok(BASE64.encode(data))
    }

    /// Base64 decode
    pub fn base64_decode(&self, data: &str) -> IfaResult<Vec<u8>> {
        self.esu
            .enforce_crossroads(&crate::sandbox_shim::Ofun::Crypto, "Irete.base64_decode")?;
        BASE64
            .decode(data)
            .map_err(|e| IfaError::Custom(format!("Base64 decode error: {}", e)))
    }

    /// Hex encode
    pub fn hex_encode(&self, data: &[u8]) -> IfaResult<String> {
        self.esu
            .enforce_crossroads(&crate::sandbox_shim::Ofun::Crypto, "Irete.hex_encode")?;
        Ok(data.iter().map(|b| format!("{:02x}", b)).collect())
    }

    /// Hex decode
    pub fn hex_decode(&self, hex: &str) -> IfaResult<Vec<u8>> {
        self.esu
            .enforce_crossroads(&crate::sandbox_shim::Ofun::Crypto, "Irete.hex_decode")?;
        if !hex.len().is_multiple_of(2) {
            return Err(IfaError::Custom("Invalid hex length".to_string()));
        }

        (0..hex.len())
            .step_by(2)
            .map(|i| {
                u8::from_str_radix(&hex[i..i + 2], 16)
                    .map_err(|e| IfaError::Custom(format!("Invalid hex: {}", e)))
            })
            .collect()
    }

    // =========================================================================
    // COMPRESSION (zstd)
    // =========================================================================

    /// Compress data with zstd (fún pọ̀)
    #[cfg(feature = "zstd")]
    pub fn funpo(&self, data: &[u8], level: i32) -> IfaResult<Vec<u8>> {
        self.esu
            .enforce_crossroads(&crate::sandbox_shim::Ofun::Crypto, "Irete.funpo")?;
        zstd::encode_all(data, level)
            .map_err(|e| IfaError::Custom(format!("Compression error: {}", e)))
    }

    #[cfg(not(feature = "zstd"))]
    pub fn funpo(&self, _data: &[u8], _level: i32) -> IfaResult<Vec<u8>> {
        self.esu
            .enforce_crossroads(&crate::sandbox_shim::Ofun::Crypto, "Irete.funpo")?;
        Err(IfaError::Runtime(
            "Compression disabled (zstd feature missing)".into(),
        ))
    }

    /// Decompress zstd data (tú) with a 64 MiB output cap to prevent decompression bombs
    #[cfg(feature = "zstd")]
    pub fn tu(&self, data: &[u8]) -> IfaResult<Vec<u8>> {
        use std::io::Read;
        const MAX_DECOMPRESSED_BYTES: u64 = 64 * 1024 * 1024;
        self.esu
            .enforce_crossroads(&crate::sandbox_shim::Ofun::Crypto, "Irete.tu")?;
        let decoder = zstd::stream::Decoder::new(data)
            .map_err(|e| IfaError::Custom(format!("Decompression error: {}", e)))?;
        let mut out = Vec::new();
        decoder
            .take(MAX_DECOMPRESSED_BYTES + 1)
            .read_to_end(&mut out)
            .map_err(|e| IfaError::Custom(format!("Decompression error: {}", e)))?;
        if out.len() as u64 > MAX_DECOMPRESSED_BYTES {
            return Err(IfaError::Custom(
                "Decompression bomb: output exceeds 64 MiB limit".into(),
            ));
        }
        Ok(out)
    }

    #[cfg(not(feature = "zstd"))]
    pub fn tu(&self, _data: &[u8]) -> IfaResult<Vec<u8>> {
        self.esu
            .enforce_crossroads(&crate::sandbox_shim::Ofun::Crypto, "Irete.tu")?;
        Err(IfaError::Runtime(
            "Decompression disabled (zstd feature missing)".into(),
        ))
    }

    /// Get compression ratio
    pub fn iwon_funpo(&self, original: usize, compressed: usize) -> IfaResult<f64> {
        self.esu
            .enforce_crossroads(&crate::sandbox_shim::Ofun::Crypto, "Irete.iwon_funpo")?;
        if original == 0 {
            return Ok(0.0);
        }
        Ok(1.0 - (compressed as f64 / original as f64))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_irete() -> Irete {
        let mut caps = crate::sandbox_shim::CapabilitySet::default();
        caps.grant(crate::sandbox_shim::Ofun::Crypto);
        Irete::new(crate::esu::Esu::new(caps))
    }

    #[test]
    fn test_sha256() {
        let irete = test_irete();
        let hash = irete.sha256_hex(b"hello").unwrap();
        assert_eq!(hash.len(), 64);
        assert!(hash.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn test_hmac() {
        let irete = test_irete();
        let key = b"secret";
        let data = b"message";

        let sig = irete.hmac_sha256(key, data).unwrap();
        assert!(irete.hmac_verify(key, data, &sig).unwrap());
        assert!(!irete.hmac_verify(key, b"wrong", &sig).unwrap());
    }

    #[test]
    fn test_base64() {
        let irete = test_irete();
        let original = b"Hello, Ifa!";
        let encoded = irete.base64_encode(original).unwrap();
        let decoded = irete.base64_decode(&encoded).unwrap();
        assert_eq!(decoded, original);
    }

    #[test]
    #[cfg(feature = "zstd")]
    fn test_compression() {
        let irete = test_irete();
        let data = b"Hello Hello Hello Hello Hello".repeat(100);
        let compressed = irete.funpo(&data, 3).unwrap();
        let decompressed = irete.tu(&compressed).unwrap();

        assert!(compressed.len() < data.len());
        assert_eq!(decompressed, data);
    }

    #[test]
    fn test_chacha20_poly1305() {
        let irete = test_irete();
        let key_vec = irete.random_bytes(32).unwrap();
        let key = &key_vec;
        let nonce_vec = irete.random_bytes(12).unwrap();
        let nonce = &nonce_vec;
        let data = b"Secret Ifa message";

        let encrypted = irete.chacha20_encrypt(key, nonce, data).unwrap();
        // Encrypted length is data + 16 bytes tag
        assert_eq!(encrypted.len(), data.len() + 16);

        let decrypted = irete.chacha20_decrypt(key, nonce, &encrypted).unwrap();
        assert_eq!(decrypted, data);
    }

    #[test]
    fn test_ed25519() {
        let irete = test_irete();
        let (priv_key, pub_key) = irete.ed25519_generate().unwrap();

        let message = b"Sign this";
        let signature = irete.ed25519_sign(&priv_key, message).unwrap();

        assert!(irete.ed25519_verify(&pub_key, message, &signature).unwrap());
        assert!(
            !irete
                .ed25519_verify(&pub_key, b"Wrong data", &signature)
                .unwrap()
        );
    }

    #[test]
    fn test_pbkdf2_hash_and_verify() {
        let irete = test_irete();
        let hash = irete.pbkdf2_hash(b"secret", b"somesalt", 1000).unwrap();
        assert_eq!(hash.len(), 32);
        assert!(
            irete
                .pbkdf2_verify(b"secret", b"somesalt", 1000, &hash)
                .unwrap()
        );
        assert!(
            !irete
                .pbkdf2_verify(b"wrong", b"somesalt", 1000, &hash)
                .unwrap()
        );
    }
}
