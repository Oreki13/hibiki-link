use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::Path,
    ptr::{null, null_mut},
    sync::Arc,
};

use anyhow::{Result, ensure};
use rcgen::{CertificateParams, KeyPair, PublicKeyData};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio_rustls::{
    TlsAcceptor,
    rustls::{
        self, DigitallySignedStruct, DistinguishedName, RootCertStore, ServerConfig,
        SignatureScheme,
        client::danger::HandshakeSignatureValid,
        crypto::{ring, verify_tls12_signature, verify_tls13_signature},
        pki_types::{CertificateDer, PrivatePkcs8KeyDer, UnixTime},
        server::{
            WebPkiClientVerifier,
            danger::{ClientCertVerified, ClientCertVerifier},
        },
    },
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};

use crate::relay::Relay;

pub fn fingerprint(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

#[derive(Serialize, Deserialize)]
pub struct Identity {
    key: Vec<u8>,
    pub devices: BTreeMap<String, String>,
    pub address: Option<std::net::Ipv4Addr>,
    // Missing in files from before the relay.
    #[serde(default)]
    pub relay: Option<Relay>,
}

impl Identity {
    pub fn load(path: &Path) -> Result<Self> {
        if path.try_exists()? {
            return Ok(serde_json::from_slice(&dpapi(fs::read(path)?, false)?)?);
        }
        let identity = Self {
            key: KeyPair::generate()?.serialize_der(),
            devices: BTreeMap::new(),
            address: None,
            relay: None,
        };
        identity.save(path)?;
        Ok(identity)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let dir = path.parent().unwrap();
        fs::create_dir_all(dir)?;
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        temp.write_all(&dpapi(serde_json::to_vec(self)?, true)?)?;
        temp.as_file().sync_all()?;
        temp.persist(path)?;
        Ok(())
    }

    pub fn server(&self, host: String) -> Result<(TlsAcceptor, String)> {
        let key = KeyPair::try_from(self.key.as_slice())?;
        let pin = fingerprint(&key.subject_public_key_info());
        let cert = CertificateParams::new(vec![host])?.self_signed(&key)?;
        let config = ServerConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()?
            .with_client_cert_verifier(Arc::new(ClientProof))
            .with_single_cert(
                vec![cert.der().clone()],
                PrivatePkcs8KeyDer::from(self.key.clone()).into(),
            )?;
        Ok((TlsAcceptor::from(Arc::new(config)), pin))
    }
}

fn dpapi(mut data: Vec<u8>, protect: bool) -> Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len().try_into()?,
        pbData: data.as_mut_ptr(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: input lives through this call. DPAPI allocates the returned blob with LocalAlloc.
    unsafe {
        let ok = if protect {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error().into());
        }
        ensure!(!output.pbData.is_null());
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(bytes)
    }
}

// Match the explicit ring feature in Cargo.toml for Android P-256 interoperability.
#[allow(
    deprecated,
    reason = "rustls 0.23 marks the non-PQ ring provider deprecated"
)]
pub fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(ring::default_provider())
}

// An Android installation has a self-signed Keystore certificate. TLS proves
// possession only. The application must authorize its exact DER fingerprint
// before accepting hello, or consume a fresh invitation and both approvals.
#[derive(Debug)]
struct ClientProof;
impl ClientCertVerifier for ClientProof {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }
    fn verify_client_cert(
        &self,
        cert: &CertificateDer<'_>,
        chain: &[CertificateDer<'_>],
        now: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        if !chain.is_empty() {
            return Err(rustls::Error::General(
                "Expected a single device certificate".into(),
            ));
        }
        let mut roots = RootCertStore::empty();
        roots.add(cert.clone())?;
        WebPkiClientVerifier::builder_with_provider(Arc::new(roots), provider())
            .build()
            .map_err(|_| rustls::Error::General("Invalid device certificate".into()))?
            .verify_client_cert(cert, chain, now)
    }
    fn verify_tls12_signature(
        &self,
        msg: &[u8],
        cert: &CertificateDer<'_>,
        sig: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(
            msg,
            cert,
            sig,
            &provider().signature_verification_algorithms,
        )
    }
    fn verify_tls13_signature(
        &self,
        msg: &[u8],
        cert: &CertificateDer<'_>,
        sig: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            msg,
            cert,
            sig,
            &provider().signature_verification_algorithms,
        )
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ECDSA_NISTP256_SHA256]
    }
}
