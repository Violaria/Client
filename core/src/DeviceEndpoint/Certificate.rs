//! An independently provisioned SPKI pin can identify the inner endpoint
//! behind a proxy or an IP without DNS. Direct DNS uses normal WebPKI.
use super::{Failure, Result};
use ArmillaryProtocol::{DeviceEndpointProfile, DeviceTransportAlpn};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use tokio_rustls::rustls::{
    self, ClientConfig, DigitallySignedStruct, Error, RootCertStore, SignatureScheme,
    client::{
        Resumption,
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
        verify_server_cert_signed_by_trust_anchor,
    },
    crypto::{
        WebPkiSupportedAlgorithms,
        aws_lc_rs::{default_provider, kx_group},
        verify_tls13_signature,
    },
    pki_types::{CertificateDer, ServerName, UnixTime},
    server::ParsedCertificate,
};

#[derive(Debug)]
struct Pinned {
    Spki: [u8; 32],
    Algorithms: WebPkiSupportedAlgorithms,
    Roots: RootCertStore,
}

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        Leaf: &CertificateDer<'_>,
        Chain: &[CertificateDer<'_>],
        _Name: &ServerName<'_>,
        _Ocsp: &[u8],
        Now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, Error> {
        let Parsed = ParsedCertificate::try_from(Leaf)?;
        let Actual: [u8; 32] = Sha256::digest(Parsed.subject_public_key_info().as_ref()).into();
        if Actual != self.Spki {
            return Err(Error::General("Device TLS public key mismatch".into()));
        }
        // WebPKI must still check validity, intended usage and signature.
        // A pinned self-signed leaf is its own local trust anchor.
        let mut Roots = self.Roots.clone();
        Roots.add(Leaf.clone())?;
        verify_server_cert_signed_by_trust_anchor(
            &Parsed,
            &Roots,
            Chain,
            Now,
            self.Algorithms.all,
        )?;
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        _Message: &[u8],
        _Cert: &CertificateDer<'_>,
        _Sig: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, Error> {
        Err(Error::General("Device TLS 1.3 required".into()))
    }
    fn verify_tls13_signature(
        &self,
        Message: &[u8],
        Cert: &CertificateDer<'_>,
        Sig: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(Message, Cert, Sig, &self.Algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.Algorithms.supported_schemes()
    }
}

pub(super) fn Configuration(Profile: &DeviceEndpointProfile) -> Result<Arc<ClientConfig>> {
    Profile.Validate().map_err(|_| Failure::Profile)?;
    let mut Provider = default_provider();
    Provider.kx_groups = vec![kx_group::X25519MLKEM768];
    let Algorithms = Provider.signature_verification_algorithms;
    let Builder = ClientConfig::builder_with_provider(Provider.into())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|_| Failure::Tls)?;
    let Roots = Roots();
    let mut Config = match &Profile.Trust.SpkiSha256 {
        Some(Pin) => {
            let mut Spki = [0; 32];
            hex::decode_to_slice(Pin, &mut Spki).map_err(|_| Failure::Profile)?;
            Builder
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(Pinned {
                    Spki,
                    Algorithms,
                    Roots,
                }))
                .with_no_client_auth()
        }
        None => Builder.with_root_certificates(Roots).with_no_client_auth(),
    };
    Config.resumption = Resumption::disabled();
    Config.enable_early_data = false;
    Config.alpn_protocols = vec![DeviceTransportAlpn.as_bytes().to_vec()];
    Ok(Config.into())
}

pub(super) fn Roots() -> RootCertStore {
    RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned())
}
