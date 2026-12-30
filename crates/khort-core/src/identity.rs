//! Ключ і сертифікат пристрою, налаштування TLS.
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{verify_tls13_signature, CryptoProvider};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{ClientConfig, DigitallySignedStruct, DistinguishedName, Error, ServerConfig, SignatureScheme};
use std::{fmt, io, path::Path, sync::Arc};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct DeviceId(pub [u8; 32]);
impl DeviceId {
    pub fn of(cert: &[u8]) -> Self {
        Self(*blake3::hash(cert).as_bytes())
    }
    pub fn parse(s: &str) -> Option<Self> {
        blake3::Hash::from_hex(s).ok().map(|h| Self(*h.as_bytes()))
    }
}
impl fmt::Display for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&blake3::Hash::from_bytes(self.0).to_hex())
    }
}
impl fmt::Debug for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}", &self.to_string()[..12])
    }
}

pub struct Identity {
    pub id: DeviceId,
    pub client: Arc<ClientConfig>,
    pub server: Arc<ServerConfig>,
    /// Для LocalSend: без сертифіката клієнта, бо їхні програми його не показують.
    pub ls_server: Arc<ServerConfig>,
    /// SHA-256 сертифіката, як прийнято в LocalSend.
    pub sha: String,
    /// Ключі пар: з ними стукаємо до довірених. Наповнює рушій.
    pub knocks: std::sync::Mutex<std::collections::HashMap<DeviceId, [u8; 32]>>,
}

impl Identity {
    /// Читає ключ із теки або створює новий під час першого запуску.
    pub fn load_or_create(dir: &Path) -> io::Result<Self> {
        let (c, k) = (dir.join("device.crt"), dir.join("device.key"));
        if c.exists() && k.exists() {
            match crate::vault::read(&k) {
                Ok(key) => {
                    // Ключ зі старої версії лежав відкрито.
                    if crate::vault::active() && !crate::vault::sealed(&std::fs::read(&k)?) { write_private(&k, &crate::vault::seal(&key))?; }
                    return Self::build(std::fs::read(c)?, key);
                }
                // Ключ від іншого облікового запису: цим пристроєм ми вже не станемо, починаємо з новим.
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied && crate::vault::sealed(&std::fs::read(&k)?) => { let _ = std::fs::rename(&k, k.with_extension("old")); }
                Err(e) => return Err(e),
            }
        }
        std::fs::create_dir_all(dir)?;
        let made = rcgen::generate_simple_self_signed(vec!["khort".into()]).map_err(io::Error::other)?;
        let (cert, key) = (made.cert.der().to_vec(), made.signing_key.serialize_der());
        write_private(&k, &crate::vault::seal(&key))?;
        std::fs::write(&c, &cert)?;
        Self::build(cert, key)
    }

    fn build(cert: Vec<u8>, key: Vec<u8>) -> io::Result<Self> {
        let id = DeviceId::of(&cert);
        let sha = sha_hex(&cert);
        // ring без постквантових ключів; aws-lc-rs має їх, але складніше збирається під Windows.
        #[allow(deprecated)]
        let p = Arc::new(rustls::crypto::ring::default_provider());
        let v = Arc::new(AnyDevice(p.clone()));
        let certs = vec![CertificateDer::from(cert)];
        let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(key));
        let tls13 = &[&rustls::version::TLS13];
        let client = ClientConfig::builder_with_provider(p.clone())
            .with_protocol_versions(tls13).map_err(io::Error::other)?
            .dangerous().with_custom_certificate_verifier(v.clone())
            .with_client_auth_cert(certs.clone(), key.clone_key()).map_err(io::Error::other)?;
        let ls_server = ServerConfig::builder_with_provider(p.clone())
            .with_protocol_versions(tls13).map_err(io::Error::other)?
            .with_no_client_auth()
            .with_single_cert(certs.clone(), key.clone_key()).map_err(io::Error::other)?;
        let server = ServerConfig::builder_with_provider(p)
            .with_protocol_versions(tls13).map_err(io::Error::other)?
            .with_client_cert_verifier(v)
            .with_single_cert(certs, key).map_err(io::Error::other)?;
        Ok(Self { id, client: Arc::new(client), server: Arc::new(server), ls_server: Arc::new(ls_server), sha, knocks: Default::default() })
    }
}

pub(crate) fn sha_hex(b: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, b).as_ref().iter().map(|x| format!("{x:02X}")).collect()
}
fn write_private(p: &Path, data: &[u8]) -> io::Result<()> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    io::Write::write_all(&mut o.open(p)?, data)
}

/// Приймає сертифікат будь-якого пристрою, але вимагає підпису його ключем.
/// Чи це ТОЙ пристрій, вирішують `send` (очікуваний id) і `recv` (дозвіл користувача).
#[derive(Debug)]
struct AnyDevice(Arc<CryptoProvider>);
impl AnyDevice {
    fn sig(&self, m: &[u8], c: &CertificateDer, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(m, c, d, &self.0.signature_verification_algorithms)
    }
}
impl ServerCertVerifier for AnyDevice {
    fn verify_server_cert(&self, _: &CertificateDer, _: &[CertificateDer], _: &ServerName, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, Error> {
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(&self, _: &[u8], _: &CertificateDer, _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
        Err(Error::General("TLS 1.2 вимкнено".into()))
    }
    fn verify_tls13_signature(&self, m: &[u8], c: &CertificateDer, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
        self.sig(m, c, d)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}
impl ClientCertVerifier for AnyDevice {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }
    fn verify_client_cert(&self, _: &CertificateDer, _: &[CertificateDer], _: UnixTime) -> Result<ClientCertVerified, Error> {
        Ok(ClientCertVerified::assertion())
    }
    fn verify_tls12_signature(&self, _: &[u8], _: &CertificateDer, _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
        Err(Error::General("TLS 1.2 вимкнено".into()))
    }
    fn verify_tls13_signature(&self, m: &[u8], c: &CertificateDer, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
        self.sig(m, c, d)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}
