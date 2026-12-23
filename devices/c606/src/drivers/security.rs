//! The C606 side of Apple Accessory Notifications' HPKE channel.
//!
//! The iPhone's security extension generates the P-256 key pair and writes
//! its private scalar and the Bluetooth identifier to the accessory; the
//! host then sends the HPKE encapsulated key and encrypts each notification
//! payload with AES-256-GCM under RFC 9180.

use hpke::aead::{AeadTag, AesGcm256};
use hpke::inout::InOutBuf;
use hpke::kdf::HkdfSha256;
use hpke::kem::DhP256HkdfSha256;
use hpke::{Deserializable, Kem as KemTrait, OpModeR, setup_receiver};

type Kem = DhP256HkdfSha256;
type Kdf = HkdfSha256;
type Aead = AesGcm256;

/// The fixed prefix of Apple's HPKE protocol-info string: `"P256-v1-<uuid>"`.
const INFO_PREFIX: &[u8] = b"P256-v1-";
/// Private P-256 scalar bytes from CryptoKit's `rawRepresentation`.
pub const PRIVATE_KEY_BYTES: usize = 32;
/// AES-GCM authentication tag bytes.
pub const TAG_BYTES: usize = 16;
/// The longest Bluetooth identifier retained for the HPKE info.
pub const IDENTIFIER_BYTES: usize = 64;

/// One live Apple notification HPKE session on the C606.
pub struct Apple {
    private: [u8; PRIVATE_KEY_BYTES],
    identifier: [u8; IDENTIFIER_BYTES],
    identifier_len: u8,
    context: Option<hpke::aead::AeadCtxR<Aead, Kdf, Kem>>,
}

impl Apple {
    /// Keep the private scalar and Bluetooth identifier from the extension
    /// until the host sends its encapsulated key.
    pub fn new(private: &[u8; PRIVATE_KEY_BYTES], identifier: &[u8]) -> Option<Self> {
        if identifier.is_empty() || identifier.len() > IDENTIFIER_BYTES {
            return None;
        }
        let mut saved = [0u8; IDENTIFIER_BYTES];
        saved[..identifier.len()].copy_from_slice(identifier);
        Some(Self {
            private: *private,
            identifier: saved,
            identifier_len: identifier.len() as u8,
            context: None,
        })
    }

    /// Complete the host's HPKE key exchange with the encapsulated key.
    pub fn exchange(&mut self, encapsulated_key: &[u8]) -> bool {
        let Some(private) = <Kem as KemTrait>::PrivateKey::from_bytes(&self.private).ok() else {
            return false;
        };
        let Some(encapsulated) = <Kem as KemTrait>::EncappedKey::from_bytes(encapsulated_key).ok()
        else {
            return false;
        };
        let mut info = heapless::Vec::<u8, 80>::new();
        if info.extend_from_slice(INFO_PREFIX).is_err()
            || info
                .extend_from_slice(&self.identifier[..usize::from(self.identifier_len)])
                .is_err()
        {
            return false;
        }
        let Ok(context) =
            setup_receiver::<Aead, Kdf, Kem>(&OpModeR::Base, &private, &encapsulated, &info)
        else {
            return false;
        };
        self.context = Some(context);
        true
    }

    /// Open one HPKE ciphertext (ciphertext followed by the 16-byte tag),
    /// replacing the buffer with its plaintext and returning its length.
    pub fn open(&mut self, message: &mut [u8]) -> Option<usize> {
        if message.len() < TAG_BYTES {
            return None;
        }
        let context = self.context.as_mut()?;
        let (body, tag) = message.split_at_mut(message.len() - TAG_BYTES);
        let tag = AeadTag::<Aead>::from_bytes(tag).ok()?;
        context
            .open_inout_detached(InOutBuf::from(&mut *body), &[], &tag)
            .ok()?;
        Some(body.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hpke::inout::InOutBuf;
    use hpke::rand_core::TryRng;
    use hpke::{OpModeS, Serializable, setup_sender_with_rng};

    struct FixedRng(u64);
    impl TryRng for FixedRng {
        type Error = core::convert::Infallible;
        fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
            Ok(self.try_next_u64()? as u32)
        }
        fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
            self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
            Ok(self.0)
        }
        fn try_fill_bytes(&mut self, out: &mut [u8]) -> Result<(), Self::Error> {
            for byte in out {
                *byte = self.try_next_u64()? as u8;
            }
            Ok(())
        }
    }
    impl hpke::rand_core::TryCryptoRng for FixedRng {}

    #[test]
    fn an_apple_p256_hpke_message_opens_with_the_shared_info() {
        let mut rng = FixedRng(7);
        let (recipient_private, recipient_public) = Kem::gen_keypair_with_rng(&mut rng);
        let (encapsulated, mut sender) = setup_sender_with_rng::<Aead, Kdf, Kem>(
            &OpModeS::Base,
            &recipient_public,
            b"P256-v1-device",
            &mut rng,
        )
        .unwrap();
        let mut message = [0u8; TAG_BYTES];
        message[..5].copy_from_slice(b"hello");
        let tag = sender
            .seal_inout_detached(InOutBuf::from(&mut message[..5]), &[])
            .unwrap();
        let tag = tag.to_bytes();
        let mut sealed = [0u8; 5 + TAG_BYTES];
        sealed[..5].copy_from_slice(&message[..5]);
        sealed[5..].copy_from_slice(&tag);
        let private = recipient_private.to_bytes();
        let private: [u8; PRIVATE_KEY_BYTES] = private.as_slice().try_into().unwrap();
        let mut receiver = Apple::new(&private, b"device").expect("identifier fits");
        assert!(receiver.exchange(&encapsulated.to_bytes()));
        let opened = receiver
            .open(&mut sealed)
            .expect("the HPKE receiver opens its sender");
        assert_eq!(&sealed[..opened], b"hello");
    }
}
