//! TLS for the two TCP legs of a volunteer tunnel, including pairing.
//! A host may select any untrusted public relay. Its per-run public key
//! is pinned in the encrypted room offer for the guest. The inner QUIC
//! handshake authenticates the actual peers independently of the relay.
use super::*;
use ring::signature::{Ed25519KeyPair, KeyPair};
use rustls::{
    CertificateError, DigitallySignedStruct, Error, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, UnixTime, alg_id},
    server::AlwaysResolvesServerRawPublicKeys,
    sign::{CertifiedKey, public_key_to_spki},
};
use tokio::net::TcpStream;
use tokio_rustls::{TlsAcceptor, TlsConnector};

const BANNER: &[u8] = b"BITWAVE-PAIR-2\n";
pub(super) type Client = tokio_rustls::client::TlsStream<TcpStream>;
pub(super) type Server = tokio_rustls::server::TlsStream<TcpStream>;
pub(super) type Pin = [u8; 32];

pub(super) struct Relay {
    pub(super) key: Pin,
    acceptor: TlsAcceptor,
}

fn check(state: &rustls::CommonState) -> Result<()> {
    ensure!(
        state.protocol_version() == Some(rustls::ProtocolVersion::TLSv1_3)
            && state.negotiated_key_exchange_group().map(|g| g.name())
                == Some(rustls::NamedGroup::X25519MLKEM768),
        "Spojení s uzlem vyžaduje X25519MLKEM768."
    );
    Ok(())
}

impl Relay {
    pub(super) fn new() -> Result<Self> {
        let der = Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new())
            .map_err(|_| anyhow::anyhow!("Nelze vytvořit klíč uzlu."))?;
        let signing = Ed25519KeyPair::from_pkcs8(der.as_ref())
            .map_err(|_| anyhow::anyhow!("Nelze načíst klíč uzlu."))?;
        let key = signing.public_key().as_ref().try_into()?;
        let provider = security::provider();
        let private = provider
            .key_provider
            .load_private_key(PrivatePkcs8KeyDer::from(der.as_ref().to_vec()).into())?;
        let spki = public_key_to_spki(&alg_id::ED25519, signing.public_key().as_ref());
        let cert = CertifiedKey::new(vec![CertificateDer::from(spki.to_vec())], private);
        let mut config = rustls::ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .with_no_client_auth()
            .with_cert_resolver(Arc::new(AlwaysResolvesServerRawPublicKeys::new(Arc::new(
                cert,
            ))));
        config.send_tls13_tickets = 0;
        Ok(Self {
            key,
            acceptor: TlsAcceptor::from(Arc::new(config)),
        })
    }

    pub(super) async fn accept(&self, mut tcp: TcpStream) -> Result<Server> {
        tcp.write_all(BANNER).await?;
        tcp.write_all(&self.key).await?;
        let stream = self.acceptor.accept(tcp).await?;
        check(stream.get_ref().1)?;
        Ok(stream)
    }
}

#[derive(Debug)]
struct RelayKey(Pin);
impl ServerCertVerifier for RelayKey {
    fn requires_raw_public_keys(&self) -> bool {
        true
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ED25519]
    }
    fn verify_server_cert(
        &self,
        leaf: &CertificateDer<'_>,
        chain: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        let expected = public_key_to_spki(&alg_id::ED25519, self.0);
        if !chain.is_empty() || leaf.as_ref() != expected.as_ref() {
            return Err(Error::InvalidCertificate(CertificateError::UnknownIssuer));
        }
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Err(Error::PeerIncompatible(
            rustls::PeerIncompatible::Tls12NotOffered,
        ))
    }
    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        sig: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        rustls::crypto::verify_tls13_signature_with_raw_key(
            message,
            &cert.as_ref().into(),
            sig,
            &security::provider().signature_verification_algorithms,
        )
    }
}

pub(super) async fn connect(mut tcp: TcpStream, expected: Option<Pin>) -> Result<(Client, Pin)> {
    let mut banner = [0; BANNER.len()];
    tcp.read_exact(&mut banner).await?;
    ensure!(banner == BANNER, "Uzel nepodporuje zabezpečené párování.");
    let mut key = [0; 32];
    tcp.read_exact(&mut key).await?;
    ensure!(
        expected.is_none_or(|pin| pin == key),
        "Změnil se klíč uzlu."
    );
    let config = rustls::ClientConfig::builder_with_provider(security::provider())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(RelayKey(key)))
        .with_no_client_auth();
    let name = ServerName::IpAddress(tcp.peer_addr()?.ip().into());
    let stream = TlsConnector::from(Arc::new(config))
        .connect(name, tcp)
        .await?;
    check(stream.get_ref().1)?;
    Ok((stream, key))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn relay_tls_rejects_classical_before_pairing() -> Result<()> {
        let relay = Relay::new()?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let addr = listener.local_addr()?;
        let client = async {
            let mut socket = TcpStream::connect(addr).await?;
            socket.read_exact(&mut [0u8; BANNER.len() + 32]).await?;
            let mut provider = iroh::tls::default_provider();
            Arc::make_mut(&mut provider)
                .kx_groups
                .retain(|g| g.name() == rustls::NamedGroup::X25519);
            ensure!(provider.kx_groups.len() == 1);
            let config = rustls::ClientConfig::builder_with_provider(provider)
                .with_protocol_versions(&[&rustls::version::TLS13])?
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(RelayKey(relay.key)))
                .with_no_client_auth();
            let connector = TlsConnector::from(Arc::new(config));
            ensure!(
                connector
                    .connect(ServerName::IpAddress(addr.ip().into()), socket)
                    .await
                    .is_err()
            );
            Ok::<_, anyhow::Error>(())
        };
        let server = async {
            let socket = listener.accept().await?.0;
            ensure!(relay.accept(socket).await.is_err());
            Ok::<_, anyhow::Error>(())
        };
        timeout(Duration::from_secs(5), async {
            tokio::try_join!(server, client)
        })
        .await??;
        Ok(())
    }
}
