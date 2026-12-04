//! UKEY2 handshake and SecureMessage encryption.
//!
//! The handshake is an unauthenticated P-256 ECDH: the client commits to its
//! key with SHA-512, the server answers with its own key, the client reveals
//! its key, and both derive the same secrets. Everything after the connection
//! response is wrapped in `SecureMessage` (AES-256-CBC + HMAC-SHA256) with a
//! per-direction sequence number that starts at 1.
//!
//! Derived from `google/ukey2` and the NearDrop reference implementation
//! (Unlicense).

use crate::quickshare::error::{QuickShareError, Result};
use crate::quickshare::frame::{read_frame, write_frame};
use crate::quickshare::proto::{consts, d2d, nearby, securemessage, ukey2};
use aes::cipher::generic_array::GenericArray;
use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use hkdf::Hkdf;
use hmac::{Hmac, KeyInit, Mac};
use prost::Message;
use sha2::{Digest, Sha256, Sha512};
use tokio::io::{AsyncRead, AsyncWrite};

type HmacSha256 = Hmac<Sha256>;
type Aes256CbcEnc = cbc::Encryptor<aes::Aes256>;
type Aes256CbcDec = cbc::Decryptor<aes::Aes256>;

/// Salt used to derive the device-to-device keys from the UKEY2 next secret.
const D2D_SALT: [u8; 32] = [
    0x82, 0xAA, 0x55, 0xA0, 0xD3, 0x97, 0xF8, 0x83, 0x46, 0xCA, 0x1C, 0xEE, 0x8D, 0x39, 0x09, 0xB9,
    0x5F, 0x13, 0xFA, 0x7D, 0xEB, 0x1D, 0x4A, 0xB3, 0x83, 0x76, 0xB8, 0x25, 0x6D, 0xA8, 0x55, 0x10,
];

/// The AEAD/handshake protocol name both sides announce.
const NEXT_PROTOCOL: &str = "AES_256_CBC-HMAC_SHA256";

pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    out.copy_from_slice(&Sha256::digest(data));
    out
}

pub fn hkdf(ikm: &[u8], salt: &[u8], info: &[u8], out: &mut [u8]) {
    Hkdf::<Sha256>::new(Some(salt), ikm)
        .expand(info, out)
        .expect("a 32 byte output is a valid HKDF-SHA256 length");
}

fn random_array<const N: usize>() -> [u8; N] {
    rand::random()
}

/// The key material both sides end up with after the handshake.
#[derive(Clone)]
pub struct SecureKeys {
    /// The authentication key the 4-digit PIN is derived from.
    pub auth_key: [u8; 32],
    send_key: [u8; 32],
    send_sig_key: [u8; 32],
    recv_key: [u8; 32],
    recv_sig_key: [u8; 32],
}

impl SecureKeys {
    /// The PIN both devices show to the user.
    pub fn pin(&self) -> String {
        pin_code(&self.auth_key)
    }
}

/// Whether this side is the initiator or the responder of the handshake.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Role {
    Client,
    Server,
}

/// The 4-digit PIN derived from the UKEY2 authentication key, as the Android
/// and NearDrop implementations compute it: a polynomial hash modulo 9973
/// where each key byte is taken as a signed value.
pub fn pin_code(auth_key: &[u8]) -> String {
    const MOD: i64 = 9973;
    let mut hash: i64 = 0;
    let mut multiplier: i64 = 1;
    for byte in auth_key {
        let signed = *byte as i8 as i64;
        hash = (hash + signed * multiplier) % MOD;
        multiplier = (multiplier * 31) % MOD;
    }
    format!("{:04}", hash.abs())
}

/// Pending handshake state of the initiator.
pub struct ClientHandshake {
    secret: p256::SecretKey,
    client_init: Vec<u8>,
    client_finish: Vec<u8>,
}

/// Pending handshake state of the responder.
pub struct ServerHandshake {
    secret: p256::SecretKey,
    client_init: Vec<u8>,
    commitment: Vec<u8>,
    server_init: Vec<u8>,
}

fn public_key_message(secret: &p256::SecretKey) -> Vec<u8> {
    use p256::elliptic_curve::sec1::ToEncodedPoint;

    let point = secret.public_key().to_encoded_point(false);
    let key = securemessage::GenericPublicKey {
        r#type: Some(consts::PUBLIC_KEY_EC_P256),
        ec_p256_public_key: Some(securemessage::EcP256PublicKey {
            x: Some(coordinate_bytes(
                point.x().expect("an uncompressed point has an x"),
            )),
            y: Some(coordinate_bytes(
                point.y().expect("an uncompressed point has a y"),
            )),
        }),
    };
    key.encode_to_vec()
}

/// Encodes a P-256 coordinate as a big-endian two's-complement integer, the
/// way Android's `BigInteger` reads it: the minimal big-endian form, with a
/// leading zero byte when the highest bit is set. Sending the raw 32 bytes
/// makes Android interpret half of all coordinates as negative and abort the
/// handshake with "Point encoding must use only non-negative integers".
fn coordinate_bytes(coordinate: &[u8]) -> Vec<u8> {
    let first_nonzero = coordinate
        .iter()
        .position(|&byte| byte != 0)
        .unwrap_or(coordinate.len());
    let coordinate = &coordinate[first_nonzero..];
    if coordinate.is_empty() {
        return vec![0];
    }
    if coordinate[0] & 0x80 != 0 {
        let mut bytes = Vec::with_capacity(coordinate.len() + 1);
        bytes.push(0);
        bytes.extend_from_slice(coordinate);
        bytes
    } else {
        coordinate.to_vec()
    }
}

fn random_secret() -> p256::SecretKey {
    loop {
        let bytes: [u8; 32] = random_array();
        if let Ok(secret) = p256::SecretKey::from_slice(&bytes) {
            return secret;
        }
    }
}

/// The first message of the initiator: its commitment to a key it has not
/// revealed yet.
pub fn client_init() -> ClientHandshake {
    let secret = random_secret();

    let client_finish = ukey2::Ukey2Message {
        message_type: Some(consts::UKEY_CLIENT_FINISH),
        message_data: Some(
            ukey2::Ukey2ClientFinished {
                public_key: Some(public_key_message(&secret)),
            }
            .encode_to_vec(),
        ),
    }
    .encode_to_vec();

    let commitment = Sha512::digest(&client_finish).to_vec();
    let client_init = ukey2::Ukey2Message {
        message_type: Some(consts::UKEY_CLIENT_INIT),
        message_data: Some(
            ukey2::Ukey2ClientInit {
                version: Some(1),
                random: Some(random_array::<32>().to_vec()),
                cipher_commitments: vec![ukey2::CipherCommitment {
                    handshake_cipher: Some(consts::UKEY_CIPHER_P256_SHA512),
                    commitment: Some(commitment.clone()),
                }],
                next_protocol: Some(NEXT_PROTOCOL.to_string()),
            }
            .encode_to_vec(),
        ),
    }
    .encode_to_vec();

    ClientHandshake {
        secret,
        client_init,
        client_finish,
    }
}

/// The bytes the initiator sends first, before the server answers.
pub fn client_init_message(handshake: &ClientHandshake) -> &[u8] {
    &handshake.client_init
}

/// Consumes the client-init message and produces the server-init answer plus
/// the state needed to finish the handshake.
pub fn server_init(client_init_message: &[u8]) -> Result<(Vec<u8>, ServerHandshake)> {
    let message = decode_ukey2(client_init_message)?;
    if message.message_type != Some(consts::UKEY_CLIENT_INIT) {
        return Err(QuickShareError::handshake("expected a UKEY2 client init"));
    }
    let init = ukey2::Ukey2ClientInit::decode(message.message_data.as_deref().unwrap_or_default())
        .map_err(|error| QuickShareError::handshake(format!("invalid client init: {error}")))?;

    if init.version != Some(1) {
        return Err(QuickShareError::handshake("unsupported UKEY2 version"));
    }
    if init.random.as_ref().is_none_or(|random| random.len() != 32) {
        return Err(QuickShareError::handshake("invalid UKEY2 client random"));
    }
    if init.next_protocol.as_deref() != Some(NEXT_PROTOCOL) {
        return Err(QuickShareError::handshake(format!(
            "unsupported next protocol {:?}",
            init.next_protocol
        )));
    }
    let commitment = init
        .cipher_commitments
        .iter()
        .find(|commitment| commitment.handshake_cipher == Some(consts::UKEY_CIPHER_P256_SHA512))
        .and_then(|commitment| commitment.commitment.clone())
        .ok_or_else(|| QuickShareError::handshake("no P-256 handshake commitment"))?;

    let secret = random_secret();
    let server_init = ukey2::Ukey2Message {
        message_type: Some(consts::UKEY_SERVER_INIT),
        message_data: Some(
            ukey2::Ukey2ServerInit {
                version: Some(1),
                random: Some(random_array::<32>().to_vec()),
                handshake_cipher: Some(consts::UKEY_CIPHER_P256_SHA512),
                public_key: Some(public_key_message(&secret)),
            }
            .encode_to_vec(),
        ),
    }
    .encode_to_vec();

    Ok((
        server_init.clone(),
        ServerHandshake {
            secret,
            client_init: client_init_message.to_vec(),
            commitment,
            server_init,
        },
    ))
}

/// Completes the initiator side once the server's answer arrived. Returns the
/// final handshake message to send and the derived keys.
pub fn client_finish(
    handshake: ClientHandshake,
    server_init_message: &[u8],
) -> Result<(Vec<u8>, SecureKeys)> {
    let message = decode_ukey2(server_init_message)?;
    if message.message_type != Some(consts::UKEY_SERVER_INIT) {
        return Err(QuickShareError::handshake("expected a UKEY2 server init"));
    }
    let init = ukey2::Ukey2ServerInit::decode(message.message_data.as_deref().unwrap_or_default())
        .map_err(|error| QuickShareError::handshake(format!("invalid server init: {error}")))?;

    if init.version != Some(1) {
        return Err(QuickShareError::handshake("unsupported UKEY2 version"));
    }
    if init.random.as_ref().is_none_or(|random| random.len() != 32) {
        return Err(QuickShareError::handshake("invalid UKEY2 server random"));
    }
    if init.handshake_cipher != Some(consts::UKEY_CIPHER_P256_SHA512) {
        return Err(QuickShareError::handshake("server picked another cipher"));
    }
    let peer_key = init
        .public_key
        .as_deref()
        .ok_or_else(|| QuickShareError::handshake("server init carried no public key"))?;

    let keys = derive_keys(
        Role::Client,
        &handshake.secret,
        peer_key,
        &handshake.client_init,
        server_init_message,
    )?;
    Ok((handshake.client_finish, keys))
}

/// Completes the responder side once the client revealed its key.
pub fn server_finish(
    handshake: ServerHandshake,
    client_finish_message: &[u8],
) -> Result<SecureKeys> {
    let message = decode_ukey2(client_finish_message)?;
    if message.message_type != Some(consts::UKEY_CLIENT_FINISH) {
        return Err(QuickShareError::handshake("expected a UKEY2 client finish"));
    }

    let commitment = Sha512::digest(client_finish_message);
    if commitment.as_slice() != handshake.commitment {
        return Err(QuickShareError::handshake(
            "the client key does not match its commitment",
        ));
    }

    let finish =
        ukey2::Ukey2ClientFinished::decode(message.message_data.as_deref().unwrap_or_default())
            .map_err(|error| {
                QuickShareError::handshake(format!("invalid client finish: {error}"))
            })?;
    let peer_key = finish
        .public_key
        .as_deref()
        .ok_or_else(|| QuickShareError::handshake("client finish carried no public key"))?;

    derive_keys(
        Role::Server,
        &handshake.secret,
        peer_key,
        &handshake.client_init,
        &handshake.server_init,
    )
}

fn decode_ukey2(message: &[u8]) -> Result<ukey2::Ukey2Message> {
    let decoded = ukey2::Ukey2Message::decode(message)
        .map_err(|error| QuickShareError::handshake(format!("invalid UKEY2 message: {error}")))?;
    match decoded.message_type {
        Some(consts::UKEY_ALERT) => Err(peer_alert(
            decoded.message_data.as_deref().unwrap_or_default(),
        )),
        // Android answers an unacceptable public key with a bare Ukey2Alert
        // frame instead of wrapping it in a Ukey2Message, so an unknown type
        // is worth a second look before it is reported as a protocol error.
        Some(message_type)
            if !(consts::UKEY_CLIENT_INIT..=consts::UKEY_CLIENT_FINISH).contains(&message_type) =>
        {
            match ukey2::Ukey2Alert::decode(message) {
                Ok(_) => Err(peer_alert(message)),
                Err(_) => Err(QuickShareError::handshake(format!(
                    "unknown UKEY2 message type {message_type}"
                ))),
            }
        }
        _ => Ok(decoded),
    }
}

fn peer_alert(message: &[u8]) -> QuickShareError {
    let detail = ukey2::Ukey2Alert::decode(message)
        .map(|alert| match alert.error_message.as_deref() {
            Some(text) if !text.is_empty() => {
                format!("the peer sent a UKEY2 alert ({:?}): {text}", alert.r#type)
            }
            _ => format!("the peer sent a UKEY2 alert ({:?})", alert.r#type),
        })
        .unwrap_or_else(|_| "the peer sent an unreadable UKEY2 alert".to_owned());
    QuickShareError::handshake(detail)
}

fn field_element(bytes: &[u8]) -> Result<p256::FieldBytes> {
    if bytes.len() > 32 {
        let start = bytes.len() - 32;
        return Ok(GenericArray::clone_from_slice(&bytes[start..]));
    }
    let mut padded = [0u8; 32];
    padded[32 - bytes.len()..].copy_from_slice(bytes);
    Ok(GenericArray::clone_from_slice(&padded))
}

fn derive_keys(
    role: Role,
    secret: &p256::SecretKey,
    peer_key: &[u8],
    client_init: &[u8],
    server_init: &[u8],
) -> Result<SecureKeys> {
    use p256::elliptic_curve::sec1::FromEncodedPoint;

    let peer = securemessage::GenericPublicKey::decode(peer_key)
        .map_err(|error| QuickShareError::handshake(format!("invalid peer public key: {error}")))?;
    if peer.r#type != Some(consts::PUBLIC_KEY_EC_P256) {
        return Err(QuickShareError::handshake("the peer key is not P-256"));
    }
    let coordinates = peer
        .ec_p256_public_key
        .ok_or_else(|| QuickShareError::handshake("the peer key has no coordinates"))?;
    let x = field_element(coordinates.x.as_deref().unwrap_or_default())?;
    let y = field_element(coordinates.y.as_deref().unwrap_or_default())?;

    let point = p256::EncodedPoint::from_affine_coordinates(&x, &y, false);
    let peer = p256::PublicKey::from_encoded_point(&point)
        .into_option()
        .ok_or_else(|| QuickShareError::handshake("the peer key is not a point on P-256"))?;

    let shared = p256::ecdh::diffie_hellman(secret.to_nonzero_scalar(), peer.as_affine());
    let mut secret_hash = [0u8; 32];
    secret_hash.copy_from_slice(Sha256::digest(shared.raw_secret_bytes()).as_slice());

    let mut ukey_info = Vec::with_capacity(client_init.len() + server_init.len());
    ukey_info.extend_from_slice(client_init);
    ukey_info.extend_from_slice(server_init);

    let mut auth_key = [0u8; 32];
    hkdf(&secret_hash, b"UKEY2 v1 auth", &ukey_info, &mut auth_key);
    let mut next_secret = [0u8; 32];
    hkdf(&secret_hash, b"UKEY2 v1 next", &ukey_info, &mut next_secret);

    let mut d2d_client = [0u8; 32];
    let mut d2d_server = [0u8; 32];
    hkdf(&next_secret, &D2D_SALT, b"client", &mut d2d_client);
    hkdf(&next_secret, &D2D_SALT, b"server", &mut d2d_server);

    let smsg_salt = sha256(b"SecureMessage");
    let mut client_key = [0u8; 32];
    let mut client_sig_key = [0u8; 32];
    let mut server_key = [0u8; 32];
    let mut server_sig_key = [0u8; 32];
    hkdf(&d2d_client, &smsg_salt, b"ENC:2", &mut client_key);
    hkdf(&d2d_client, &smsg_salt, b"SIG:1", &mut client_sig_key);
    hkdf(&d2d_server, &smsg_salt, b"ENC:2", &mut server_key);
    hkdf(&d2d_server, &smsg_salt, b"SIG:1", &mut server_sig_key);

    let (send_key, send_sig_key, recv_key, recv_sig_key) = match role {
        Role::Client => (client_key, client_sig_key, server_key, server_sig_key),
        Role::Server => (server_key, server_sig_key, client_key, client_sig_key),
    };

    Ok(SecureKeys {
        auth_key,
        send_key,
        send_sig_key,
        recv_key,
        recv_sig_key,
    })
}

fn aes_encrypt(key: &[u8; 32], iv: &[u8; 16], plain: &[u8]) -> Vec<u8> {
    Aes256CbcEnc::new(GenericArray::from_slice(key), GenericArray::from_slice(iv))
        .encrypt_padded_vec_mut::<Pkcs7>(plain)
}

fn aes_decrypt(key: &[u8; 32], iv: &[u8; 16], ciphertext: &[u8]) -> Result<Vec<u8>> {
    Aes256CbcDec::new(GenericArray::from_slice(key), GenericArray::from_slice(iv))
        .decrypt_padded_vec_mut::<Pkcs7>(ciphertext)
        .map_err(|_| QuickShareError::protocol("invalid AES-CBC padding"))
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC accepts a key of any length");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

/// Wraps outgoing frames in `SecureMessage` and encrypts them.
pub struct SecureWriter<W> {
    inner: W,
    key: [u8; 32],
    sig_key: [u8; 32],
    sequence: i32,
}

impl<W> SecureWriter<W>
where
    W: AsyncWrite + Unpin,
{
    pub fn new(inner: W, keys: &SecureKeys) -> Self {
        Self {
            inner,
            key: keys.send_key,
            sig_key: keys.send_sig_key,
            sequence: 0,
        }
    }

    /// Sends an offline frame, encrypted and signed.
    pub async fn send(&mut self, frame: &nearby::OfflineFrame) -> Result<()> {
        self.sequence += 1;
        let message = d2d::DeviceToDeviceMessage {
            message: Some(frame.encode_to_vec()),
            sequence_number: Some(self.sequence),
        };

        let iv: [u8; 16] = random_array();
        let body = aes_encrypt(&self.key, &iv, &message.encode_to_vec());
        let metadata = securemessage::GcmMetadata {
            r#type: Some(consts::GCM_DEVICE_TO_DEVICE_MESSAGE),
            version: Some(1),
        };
        let header_and_body = securemessage::HeaderAndBody {
            header: Some(securemessage::Header {
                signature_scheme: Some(consts::SIG_HMAC_SHA256),
                encryption_scheme: Some(consts::ENC_AES_256_CBC),
                verification_key_id: None,
                decryption_key_id: None,
                iv: Some(iv.to_vec()),
                public_metadata: Some(metadata.encode_to_vec()),
                associated_data_length: None,
            }),
            body: Some(body),
        };
        let header_and_body = header_and_body.encode_to_vec();
        let signature = hmac_sha256(&self.sig_key, &header_and_body);
        let message = securemessage::SecureMessage {
            header_and_body: Some(header_and_body),
            signature: Some(signature),
        };
        write_frame(&mut self.inner, &message.encode_to_vec()).await
    }

    /// Sends the final unencrypted frame, when the peer does not expect a
    /// SecureMessage yet.
    pub async fn send_plain(&mut self, frame: &nearby::OfflineFrame) -> Result<()> {
        write_frame(&mut self.inner, &frame.encode_to_vec()).await
    }
}

/// Reads `SecureMessage` frames and returns the decrypted offline frames.
pub struct SecureReader<R> {
    inner: R,
    key: [u8; 32],
    sig_key: [u8; 32],
    sequence: i32,
}

impl<R> SecureReader<R>
where
    R: AsyncRead + Unpin,
{
    pub fn new(inner: R, keys: &SecureKeys) -> Self {
        Self {
            inner,
            key: keys.recv_key,
            sig_key: keys.recv_sig_key,
            sequence: 0,
        }
    }

    pub async fn recv(&mut self) -> Result<nearby::OfflineFrame> {
        let raw = read_frame(&mut self.inner).await?;
        let message = securemessage::SecureMessage::decode(raw.as_slice()).map_err(|error| {
            QuickShareError::protocol(format!("invalid SecureMessage: {error}"))
        })?;
        let header_and_body = message
            .header_and_body
            .ok_or_else(|| QuickShareError::protocol("SecureMessage without a body"))?;

        let mut mac =
            HmacSha256::new_from_slice(&self.sig_key).expect("HMAC accepts any key length");
        mac.update(&header_and_body);
        mac.verify_slice(
            message
                .signature
                .as_deref()
                .ok_or_else(|| QuickShareError::protocol("SecureMessage without a signature"))?,
        )
        .map_err(|_| QuickShareError::protocol("SecureMessage signature mismatch"))?;

        let envelope = securemessage::HeaderAndBody::decode(header_and_body.as_slice())
            .map_err(|error| QuickShareError::protocol(format!("invalid header: {error}")))?;
        let header = envelope
            .header
            .ok_or_else(|| QuickShareError::protocol("SecureMessage without a header"))?;
        if header.encryption_scheme != Some(consts::ENC_AES_256_CBC)
            || header.signature_scheme != Some(consts::SIG_HMAC_SHA256)
        {
            return Err(QuickShareError::protocol(
                "unsupported SecureMessage schemes",
            ));
        }
        let iv = header
            .iv
            .as_deref()
            .ok_or_else(|| QuickShareError::protocol("SecureMessage without an IV"))?;
        if iv.len() != 16 {
            return Err(QuickShareError::protocol(
                "SecureMessage IV is not 16 bytes",
            ));
        }
        let mut iv_bytes = [0u8; 16];
        iv_bytes.copy_from_slice(iv);

        let plain = aes_decrypt(
            &self.key,
            &iv_bytes,
            envelope.body.as_deref().unwrap_or_default(),
        )?;
        let message = d2d::DeviceToDeviceMessage::decode(plain.as_slice())
            .map_err(|error| QuickShareError::protocol(format!("invalid message: {error}")))?;

        self.sequence += 1;
        if message.sequence_number != Some(self.sequence) {
            return Err(QuickShareError::protocol(format!(
                "out-of-order message: expected {}, got {:?}",
                self.sequence, message.sequence_number
            )));
        }

        nearby::OfflineFrame::decode(message.message.as_deref().unwrap_or_default())
            .map_err(|error| QuickShareError::protocol(format!("invalid offline frame: {error}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pin_is_four_digits() {
        for seed in 0u8..32 {
            let key = [seed; 32];
            let pin = pin_code(&key);
            assert_eq!(pin.len(), 4, "{pin}");
            assert!(pin.chars().all(|c| c.is_ascii_digit()), "{pin}");
        }
    }

    #[test]
    fn coordinates_are_encoded_as_non_negative_big_integers() {
        use p256::elliptic_curve::sec1::ToEncodedPoint;

        for _ in 0..64 {
            let secret = random_secret();
            let point = secret.public_key().to_encoded_point(false);
            let encoded = public_key_message(&secret);
            let key = securemessage::GenericPublicKey::decode(encoded.as_slice()).unwrap();
            let coordinates = key.ec_p256_public_key.unwrap();
            let x = coordinates.x.unwrap();
            let y = coordinates.y.unwrap();

            for coordinate in [&x, &y] {
                assert!(!coordinate.is_empty());
                assert!(coordinate.len() <= 33);
                if coordinate.len() == 33 {
                    // The sign byte Android's `BigInteger` needs.
                    assert_eq!(coordinate[0], 0);
                } else {
                    assert!(
                        coordinate[0] & 0x80 == 0,
                        "a 32-byte coordinate is read as negative"
                    );
                }
            }

            // A peer rebuilds the point from the padded coordinate.
            assert_eq!(
                field_element(&x).unwrap().as_slice(),
                point.x().unwrap().as_slice()
            );
            assert_eq!(
                field_element(&y).unwrap().as_slice(),
                point.y().unwrap().as_slice()
            );
        }
    }

    #[test]
    fn a_padded_coordinate_round_trips() {
        let coordinate = [0xABu8; 32];
        let padded = coordinate_bytes(&coordinate);
        assert_eq!(padded.len(), 33);
        assert_eq!(padded[0], 0);
        assert_eq!(field_element(&padded).unwrap().as_slice(), coordinate);
    }

    #[test]
    fn both_sides_derive_the_same_keys() {
        let client = client_init();
        let (server_init_message, server) =
            server_init(client_init_message(&client)).expect("the server accepts the client init");
        let (client_finish_message, client_keys) = client_finish(client, &server_init_message)
            .expect("the client accepts the server init");
        let server_keys =
            server_finish(server, &client_finish_message).expect("the commitment matches");

        assert_eq!(client_keys.auth_key, server_keys.auth_key);
        assert_eq!(client_keys.send_key, server_keys.recv_key);
        assert_eq!(client_keys.recv_key, server_keys.send_key);
        assert_eq!(client_keys.send_sig_key, server_keys.recv_sig_key);
        assert_eq!(client_keys.pin(), server_keys.pin());
    }

    #[test]
    fn a_tampered_client_finish_is_rejected() {
        let client = client_init();
        let (server_init_message, server) = server_init(client_init_message(&client)).unwrap();
        let (_, _) = client_finish(client, &server_init_message).unwrap();

        // A different key exchange: its finish message cannot match the
        // commitment the server recorded.
        let other = client_init();
        let (other_finish, _) = client_finish(other, &server_init_message).unwrap();
        let error = server_finish(server, &other_finish)
            .map(|_| ())
            .unwrap_err();
        assert!(matches!(error, QuickShareError::Handshake(_)));
    }

    #[tokio::test]
    async fn secure_messages_round_trip() {
        let client = client_init();
        let (server_init_message, server) = server_init(client_init_message(&client)).unwrap();
        let (client_finish_message, client_keys) =
            client_finish(client, &server_init_message).unwrap();
        let server_keys = server_finish(server, &client_finish_message).unwrap();

        let (client_stream, server_stream) = tokio::io::duplex(4096);
        let mut writer = SecureWriter::new(client_stream, &client_keys);
        let mut reader = SecureReader::new(server_stream, &server_keys);

        let frame = nearby::OfflineFrame {
            version: Some(consts::VERSION_V1),
            v1: Some(nearby::V1Frame {
                r#type: Some(consts::FRAME_KEEP_ALIVE),
                keep_alive: Some(nearby::KeepAliveFrame {
                    ack: Some(true),
                    seq_num: Some(7),
                }),
                ..Default::default()
            }),
        };
        writer.send(&frame).await.unwrap();
        assert_eq!(reader.recv().await.unwrap(), frame);

        // The second message must use the next sequence number on both sides.
        writer.send(&frame).await.unwrap();
        assert_eq!(reader.recv().await.unwrap(), frame);
    }
}
