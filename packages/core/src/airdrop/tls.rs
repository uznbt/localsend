//! TLS material for AirDrop.
//!
//! Every AirDrop peer presents a self-signed certificate; in "everyone" mode
//! nobody validates the chain, and the certificate is only a container for the
//! public key that signs the handshake. `Contacts Only` is the mode that needs
//! an Apple-issued certificate, which a non-Apple device cannot have, so this
//! module deliberately verifies nothing beyond the handshake signature.

use crate::airdrop::error::{AirdropError, Result};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{verify_tls12_signature, verify_tls13_signature, WebPkiSupportedAlgorithms};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{DigitallySignedStruct, DistinguishedName, Error, SignatureScheme};
use std::sync::Arc;

/// A self-signed identity: the certificate and the private key that matches it.
pub struct Identity {
    pub certificate_pem: String,
    pub private_key_pem: String,
}

impl Identity {
    /// Creates a fresh ECDSA P-256 identity whose common name is the device
    /// name the receiver shows in `/Discover`.
    pub fn generate(computer_name: &str) -> Result<Self> {
        let key = rcgen::KeyPair::generate().map_err(tls_error)?;
        let mut params = rcgen::CertificateParams::default();
        params
            .distinguished_name
            .push(rcgen::DnType::CommonName, computer_name);
        let certificate = params.self_signed(&key).map_err(tls_error)?;
        Ok(Self {
            certificate_pem: certificate.pem(),
            private_key_pem: key.serialize_pem(),
        })
    }
}

/// Builds the TLS acceptor configuration. Client certificates are requested
/// but not required: AirDrop senders present one, but a sender that does not
/// is still allowed to transfer.
pub fn server_config(identity: &Identity) -> Result<Arc<rustls::ServerConfig>> {
    install_provider();
    let certificate =
        CertificateDer::from_pem_slice(identity.certificate_pem.as_bytes()).map_err(tls_error)?;
    let key =
        PrivateKeyDer::from_pem_slice(identity.private_key_pem.as_bytes()).map_err(tls_error)?;
    let config = rustls::ServerConfig::builder()
        .with_client_cert_verifier(Arc::new(PermissiveClientVerifier))
        .with_single_cert(vec![certificate], key)
        .map_err(tls_error)?;
    Ok(Arc::new(config))
}

/// Builds the TLS connector configuration. The receiver certificate is not
/// validated, matching sharingd's behaviour in "everyone" mode.
pub fn client_config(identity: Option<&Identity>) -> Result<Arc<rustls::ClientConfig>> {
    install_provider();
    let builder = rustls::ClientConfig::builder()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PermissiveServerVerifier));
    let config = match identity {
        Some(identity) => {
            let certificate = CertificateDer::from_pem_slice(identity.certificate_pem.as_bytes())
                .map_err(tls_error)?;
            let key = PrivateKeyDer::from_pem_slice(identity.private_key_pem.as_bytes())
                .map_err(tls_error)?;
            builder
                .with_client_auth_cert(vec![certificate], key)
                .map_err(tls_error)?
        }
        None => builder.with_no_client_auth(),
    };
    Ok(Arc::new(config))
}

fn install_provider() {
    // The first caller wins; every later call is a no-op.
    let _ = rustls::crypto::ring::default_provider().install_default();
}

fn algorithms() -> WebPkiSupportedAlgorithms {
    rustls::crypto::ring::default_provider().signature_verification_algorithms
}

fn tls_error(error: impl std::fmt::Display) -> AirdropError {
    AirdropError::Tls(error.to_string())
}

#[derive(Debug)]
struct PermissiveClientVerifier;

impl ClientCertVerifier for PermissiveClientVerifier {
    fn offer_client_auth(&self) -> bool {
        true
    }

    fn client_auth_mandatory(&self) -> bool {
        false
    }

    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _now: UnixTime,
    ) -> std::result::Result<ClientCertVerified, Error> {
        // Anyone may connect: the certificate proves possession of a key, not
        // an identity, and AirDrop "everyone" mode accepts exactly that.
        Ok(ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, Error> {
        verify_tls12_signature(message, cert, dss, &algorithms())
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(message, cert, dss, &algorithms())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        algorithms().supported_schemes()
    }
}

#[derive(Debug)]
struct PermissiveServerVerifier;

impl ServerCertVerifier for PermissiveServerVerifier {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, Error> {
        verify_tls12_signature(message, cert, dss, &algorithms())
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(message, cert, dss, &algorithms())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        algorithms().supported_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identities_have_a_certificate_and_a_key() {
        let identity = Identity::generate("Test box").unwrap();
        assert!(identity
            .certificate_pem
            .starts_with("-----BEGIN CERTIFICATE-----"));
        assert!(identity.private_key_pem.contains("PRIVATE KEY"));
        server_config(&identity).unwrap();
        client_config(Some(&identity)).unwrap();
        client_config(None).unwrap();
    }
}
