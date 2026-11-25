//! TLS client configuration and streams (rustls with the ring provider).
//!
//! The port has no TypeScript file for this: it replaces the TLS layer of Node's `https` module
//! as `http-config.ts` configures it (`new https.Agent({ ca })`, with the CA bundle read from
//! `ZCODE_AGENT_CA_CERT`). Protocol versions are TLS 1.2 and 1.3, the trust store is the
//! Mozilla root set of `webpki-roots` plus the certificates of an optional extra PEM bundle,
//! and the only ALPN protocol offered is `http/1.1`.
//!
//! Differences from the TypeScript code: Node's `ca` option replaces the default store, while
//! here the extra certificates are added to it (a corporate proxy CA never removes the public
//! roots). Failures carry Node-style codes (`CERT_HAS_EXPIRED`,
//! `UNABLE_TO_VERIFY_LEAF_SIGNATURE`, ...) because the TypeScript failure classifier
//! (`failure-tls.ts`) recognizes a TLS failure by a code containing `CERT` or `TLS`, or the code
//! `UNABLE_TO_VERIFY_LEAF_SIGNATURE`.

use std::fmt;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;

use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{CertificateError, ClientConfig, ClientConnection, RootCertStore, StreamOwned};

use crate::error::{NetError, NetResult};
use crate::http1::Io;

/// A built TLS client configuration; cheap to clone (the configuration is shared).
#[derive(Clone)]
pub struct TlsConfig {
    config: Arc<ClientConfig>,
    extra_roots: usize,
}

impl fmt::Debug for TlsConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TlsConfig")
            .field("extra_roots", &self.extra_roots)
            .finish()
    }
}

impl TlsConfig {
    /// Builds a configuration trusting the `webpki-roots` set plus every certificate found in
    /// `extra_ca_pem` (a PEM bundle; `None` adds nothing). A bundle without a usable
    /// certificate is an error, so a wrong CA file is never silently ignored.
    pub fn new(extra_ca_pem: Option<&[u8]>) -> NetResult<TlsConfig> {
        let mut roots = RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let mut extra_roots = 0;
        if let Some(pem) = extra_ca_pem {
            for item in CertificateDer::pem_slice_iter(pem) {
                let certificate = item.map_err(|err| NetError::Tls {
                    code: "ERR_TLS_CA_INVALID",
                    message: format!("cannot read the extra CA certificates: {err}"),
                })?;
                roots.add(certificate).map_err(|err| NetError::Tls {
                    code: "ERR_TLS_CA_INVALID",
                    message: format!("an extra CA certificate is not usable: {err}"),
                })?;
                extra_roots += 1;
            }
            if extra_roots == 0 {
                return Err(NetError::Tls {
                    code: "ERR_TLS_CA_INVALID",
                    message: "the extra CA file contains no certificate".to_string(),
                });
            }
        }
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let mut config = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|err| NetError::Tls {
                code: "ERR_TLS_CONFIG",
                message: format!("cannot select the TLS protocol versions: {err}"),
            })?
            .with_root_certificates(roots)
            .with_no_client_auth();
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(TlsConfig {
            config: Arc::new(config),
            extra_roots,
        })
    }

    /// How many certificates of the extra PEM bundle were added to the trust store.
    pub fn extra_roots(&self) -> usize {
        self.extra_roots
    }

    /// Runs the TLS handshake with `host` over `stream` and returns the secured stream. `host`
    /// is a DNS name or an IP literal (without brackets) and is checked against the server
    /// certificate. The handshake blocks; interrupt it by shutting the socket down.
    pub fn connect<S: Io>(&self, mut stream: S, host: &str) -> NetResult<TlsStream<S>> {
        let name = ServerName::try_from(host.to_string()).map_err(|_| NetError::Tls {
            code: "ERR_TLS_INVALID_SERVERNAME",
            message: format!("{host:?} is not a valid TLS server name"),
        })?;
        let mut conn = ClientConnection::new(self.config.clone(), name).map_err(tls_error)?;
        while conn.is_handshaking() {
            conn.complete_io(&mut stream).map_err(classify_io_error)?;
        }
        Ok(TlsStream {
            inner: StreamOwned::new(conn, stream),
        })
    }
}

/// A TLS session over another stream. Reads and writes are plain `io::Read` and `io::Write`;
/// a peer that closes without `close_notify` shows up as `ErrorKind::UnexpectedEof` on read.
pub struct TlsStream<S: Io> {
    inner: StreamOwned<ClientConnection, S>,
}

impl<S: Io> TlsStream<S> {
    /// The negotiated protocol version (`TLSv1.3`), when the handshake is done.
    pub fn protocol_version(&self) -> Option<&'static str> {
        match self.inner.conn.protocol_version()? {
            rustls::ProtocolVersion::TLSv1_3 => Some("TLSv1.3"),
            rustls::ProtocolVersion::TLSv1_2 => Some("TLSv1.2"),
            _ => None,
        }
    }
}

impl<S: Io> Read for TlsStream<S> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.inner.read(buf)
    }
}

impl<S: Io> Write for TlsStream<S> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.inner.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

impl<S: Io> Io for TlsStream<S> {
    fn socket(&self) -> &TcpStream {
        self.inner.sock.socket()
    }
}

/// The Node-style code of a certificate failure.
fn certificate_code(error: &CertificateError) -> &'static str {
    match error {
        CertificateError::Expired | CertificateError::ExpiredContext { .. } => "CERT_HAS_EXPIRED",
        CertificateError::NotValidYet | CertificateError::NotValidYetContext { .. } => {
            "CERT_NOT_YET_VALID"
        }
        CertificateError::UnknownIssuer => "UNABLE_TO_VERIFY_LEAF_SIGNATURE",
        CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. } => {
            "ERR_TLS_CERT_ALTNAME_INVALID"
        }
        CertificateError::Revoked => "CERT_REVOKED",
        CertificateError::BadSignature => "ERR_TLS_CERT_SIGNATURE_INVALID",
        CertificateError::BadEncoding => "ERR_TLS_CERT_BAD_ENCODING",
        _ => "CERT_UNTRUSTED",
    }
}

/// Turns a rustls error into a [`NetError::Tls`] with a Node-style code.
fn tls_error(error: rustls::Error) -> NetError {
    let code = match &error {
        rustls::Error::InvalidCertificate(inner) => certificate_code(inner),
        rustls::Error::AlertReceived(_) => "ERR_TLS_ALERT_RECEIVED",
        rustls::Error::PeerIncompatible(_) => "ERR_TLS_PEER_INCOMPATIBLE",
        rustls::Error::PeerMisbehaved(_) => "ERR_TLS_PEER_MISBEHAVED",
        rustls::Error::NoCertificatesPresented | rustls::Error::InvalidCertRevocationList(_) => {
            "CERT_UNTRUSTED"
        }
        _ => "ERR_TLS_HANDSHAKE_FAILED",
    };
    NetError::Tls {
        code,
        message: error.to_string(),
    }
}

/// Classifies an I/O error that came out of a TLS or plain socket: a rustls error carried inside
/// the `io::Error` becomes `Tls`, anything else stays `Io`.
pub fn classify_io_error(err: io::Error) -> NetError {
    let inner = err
        .get_ref()
        .and_then(|source| source.downcast_ref::<rustls::Error>());
    match inner {
        Some(error) => tls_error(error.clone()),
        None => NetError::Io(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::time::{Duration, Instant};

    /// The DigiCert TLS ECC P384 Root G5 root certificate, copied from the comment of
    /// `vendor/webpki-roots/src/lib.rs` (a public root; used here only as a parsable CA).
    const DIGICERT_ECC_P384_ROOT_G5: &str = "-----BEGIN CERTIFICATE-----
MIICGTCCAZ+gAwIBAgIQCeCTZaz32ci5PhwLBCou8zAKBggqhkjOPQQDAzBOMQsw
CQYDVQQGEwJVUzEXMBUGA1UEChMORGlnaUNlcnQsIEluYy4xJjAkBgNVBAMTHURp
Z2lDZXJ0IFRMUyBFQ0MgUDM4NCBSb290IEc1MB4XDTIxMDExNTAwMDAwMFoXDTQ2
MDExNDIzNTk1OVowTjELMAkGA1UEBhMCVVMxFzAVBgNVBAoTDkRpZ2lDZXJ0LCBJ
bmMuMSYwJAYDVQQDEx1EaWdpQ2VydCBUTFMgRUNDIFAzODQgUm9vdCBHNTB2MBAG
ByqGSM49AgEGBSuBBAAiA2IABMFEoc8Rl1Ca3iOCNQfN0MsYndLxf3c1TzvdlHJS
7cI7+Oz6e2tYIOyZrsn8aLN1udsJ7MgT9U7GCh1mMEy7H0cKPGEQQil8pQgO4CLp
0zVozptjn4S1mU1YoI71VOeVyaNCMEAwHQYDVR0OBBYEFMFRRVBZqz7nLFr6ICIS
B4CIfBFqMA4GA1UdDwEB/wQEAwIBhjAPBgNVHRMBAf8EBTADAQH/MAoGCCqGSM49
BAMDA2gAMGUCMQCJao1H5+z8blUD2WdsJk6Dxv3J+ysTvLd6jLRl0mlpYxNjOyZQ
LgGheQaRnUi/wr4CMEfDFXuxoJGZSZOoPHzoRgaLLPIxAJSdYsiJvRmEFOml+wG4
DXZDjC5Ty3zfDBeWUA==
-----END CERTIFICATE-----
";

    #[test]
    fn the_default_configuration_trusts_the_bundled_roots() {
        let config = TlsConfig::new(None).unwrap();
        assert_eq!(config.extra_roots(), 0);
        assert_eq!(config.config.alpn_protocols, vec![b"http/1.1".to_vec()]);
        assert!(webpki_roots::TLS_SERVER_ROOTS.len() > 100);
        assert!(format!("{config:?}").contains("extra_roots"));
    }

    #[test]
    fn extra_ca_certificates_are_loaded_from_pem() {
        let config = TlsConfig::new(Some(DIGICERT_ECC_P384_ROOT_G5.as_bytes())).unwrap();
        assert_eq!(config.extra_roots(), 1);
        let twice = format!(
            "junk before\n{DIGICERT_ECC_P384_ROOT_G5}\nbetween\n{DIGICERT_ECC_P384_ROOT_G5}"
        );
        assert_eq!(
            TlsConfig::new(Some(twice.as_bytes()))
                .unwrap()
                .extra_roots(),
            2
        );
    }

    #[test]
    fn a_bundle_without_certificates_or_with_damage_is_an_error() {
        for bad in [
            &b""[..],
            b"not a pem file",
            b"-----BEGIN CERTIFICATE-----\n!!!\n-----END CERTIFICATE-----\n",
        ] {
            let err = TlsConfig::new(Some(bad)).unwrap_err();
            assert!(err.is_tls(), "{err}");
            assert!(err.code().contains("TLS"), "{}", err.code());
        }
    }

    #[test]
    fn certificate_failures_map_to_node_codes() {
        let cases = [
            (CertificateError::Expired, "CERT_HAS_EXPIRED"),
            (CertificateError::NotValidYet, "CERT_NOT_YET_VALID"),
            (
                CertificateError::UnknownIssuer,
                "UNABLE_TO_VERIFY_LEAF_SIGNATURE",
            ),
            (
                CertificateError::NotValidForName,
                "ERR_TLS_CERT_ALTNAME_INVALID",
            ),
            (CertificateError::Revoked, "CERT_REVOKED"),
            (
                CertificateError::BadSignature,
                "ERR_TLS_CERT_SIGNATURE_INVALID",
            ),
            (CertificateError::BadEncoding, "ERR_TLS_CERT_BAD_ENCODING"),
        ];
        for (error, code) in cases {
            let mapped = tls_error(rustls::Error::InvalidCertificate(error));
            assert_eq!(mapped.code(), code);
            // The rule of `isTlsFailure` in failure-tls.ts.
            assert!(
                code.contains("CERT")
                    || code.contains("TLS")
                    || code == "UNABLE_TO_VERIFY_LEAF_SIGNATURE",
                "{code} would not be seen as TLS"
            );
        }
        let alert = tls_error(rustls::Error::AlertReceived(
            rustls::AlertDescription::HandshakeFailure,
        ));
        assert_eq!(alert.code(), "ERR_TLS_ALERT_RECEIVED");
    }

    #[test]
    fn rustls_errors_inside_io_errors_are_recovered() {
        let wrapped = io::Error::new(
            io::ErrorKind::InvalidData,
            rustls::Error::InvalidCertificate(CertificateError::Expired),
        );
        assert_eq!(classify_io_error(wrapped).code(), "CERT_HAS_EXPIRED");
        let plain = classify_io_error(io::Error::from(io::ErrorKind::ConnectionReset));
        assert!(matches!(plain, NetError::Io(_)));
    }

    #[test]
    fn invalid_server_names_are_refused_before_any_io() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let socket = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let config = TlsConfig::new(None).unwrap();
        let err = config
            .connect(socket, "bad name!")
            .err()
            .expect("an invalid name must fail");
        assert_eq!(err.code(), "ERR_TLS_INVALID_SERVERNAME");
    }

    #[test]
    fn a_server_that_speaks_plain_text_fails_the_handshake() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut peer, _) = listener.accept().unwrap();
            let mut hello = [0u8; 512];
            let _ = peer.read(&mut hello);
            let _ = peer.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n");
        });
        let socket = TcpStream::connect(address).unwrap();
        let config = TlsConfig::new(None).unwrap();
        let err = config
            .connect(socket, "localhost")
            .err()
            .expect("plain text is not TLS");
        server.join().unwrap();
        assert!(err.is_tls(), "{err}");
        assert!(err.code().contains("TLS"), "{}", err.code());
    }

    #[test]
    fn a_silent_server_is_interrupted_by_shutting_the_socket_down() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (peer, _) = listener.accept().unwrap();
            std::thread::sleep(Duration::from_millis(150));
            drop(peer);
        });
        let socket = TcpStream::connect(address).unwrap();
        let interrupter = socket.try_clone().unwrap();
        let canceller = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            let _ = interrupter.shutdown(std::net::Shutdown::Both);
        });
        let config = TlsConfig::new(None).unwrap();
        let started = Instant::now();
        let result = config.connect(socket, "localhost");
        let waited = started.elapsed();
        canceller.join().unwrap();
        server.join().unwrap();
        assert!(result.is_err());
        assert!(
            waited < Duration::from_millis(140),
            "the handshake was interrupted after {waited:?}"
        );
    }
}
