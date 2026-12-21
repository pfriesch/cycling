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

/// Open one HPKE ciphertext with the accessory's private key and the host's
/// encapsulated key. `message` holds ciphertext followed by the 16-byte
/// AES-GCM tag; on success it is replaced by the plaintext and its length
/// returned. An empty AAD matches the Accessory Notifications envelope.
pub fn open(
    private_key: &[u8; PRIVATE_KEY_BYTES],
    identifier: &[u8],
    encapsulated_key: &[u8],
    message: &mut [u8],
) -> Option<usize> {
    if identifier.len() > IDENTIFIER_BYTES || message.len() < TAG_BYTES {
        return None;
    }
    let private = <Kem as KemTrait>::PrivateKey::from_bytes(private_key).ok()?;
    let encapsulated = <Kem as KemTrait>::EncappedKey::from_bytes(encapsulated_key).ok()?;
    let mut info = heapless::Vec::<u8, 80>::new();
    info.extend_from_slice(INFO_PREFIX).ok()?;
    info.extend_from_slice(identifier).ok()?;
    let mut context =
        setup_receiver::<Aead, Kdf, Kem>(&OpModeR::Base, &private, &encapsulated, &info).ok()?;
    let (body, tag) = message.split_at_mut(message.len() - TAG_BYTES);
    let tag = AeadTag::<Aead>::from_bytes(tag).ok()?;
    context
        .open_inout_detached(InOutBuf::from(&mut *body), &[], &tag)
        .ok()?;
    Some(body.len())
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
        let opened = open(&private, b"device", &encapsulated.to_bytes(), &mut sealed)
            .expect("the HPKE receiver opens its sender");
        assert_eq!(&sealed[..opened], b"hello");
    }
}
