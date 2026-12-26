//! One policy for every Iroh endpoint, including discovery, relay tunnels
//! and TLS to relay services. No user-controlled capability bit grants access.
use super::*;
use iroh::endpoint::{AfterHandshakeOutcome, Builder, EndpointHooks, presets::Preset};
use rustls::{NamedGroup, crypto::CryptoProvider};

const REQUIRED: NamedGroup = NamedGroup::X25519MLKEM768;
pub(super) fn provider() -> Arc<CryptoProvider> {
    let mut provider = iroh::tls::default_provider();
    let config = Arc::make_mut(&mut provider);
    config.kx_groups.retain(|group| group.name() == REQUIRED);
    config.cipher_suites.retain(|suite| suite.tls13().is_some());
    provider
}

pub(super) fn endpoint(preset: impl Preset) -> Builder {
    Endpoint::builder(preset)
        .crypto_provider(provider())
        .hooks(RequireHybrid)
}

pub(super) fn verified(conn: &Connection) -> bool {
    conn.handshake_data()
        .and_then(|data| data.downcast::<noq::crypto::rustls::HandshakeData>().ok())
        .and_then(|data| data.negotiated_key_exchange_group)
        == Some(REQUIRED)
}

#[derive(Debug)]
struct RequireHybrid;
impl EndpointHooks for RequireHybrid {
    async fn after_handshake(&self, conn: &Connection) -> AfterHandshakeOutcome {
        if verified(conn) {
            AfterHandshakeOutcome::Accept
        } else {
            AfterHandshakeOutcome::Reject {
                error_code: 34u32.into(),
                reason: b"X25519MLKEM768 required".to_vec(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn classical() -> Builder {
        let mut p = iroh::tls::default_provider();
        Arc::make_mut(&mut p)
            .kx_groups
            .retain(|group| group.name() == NamedGroup::X25519);
        assert_eq!(p.kx_groups.len(), 1);
        Endpoint::builder(presets::Minimal).crypto_provider(p)
    }

    async fn pair(client: Builder, server: Builder) -> Result<(bool, bool)> {
        let bind = |ep: Builder| {
            ep.relay_mode(iroh::RelayMode::Disabled)
                .bind_addr("127.0.0.1:0")
        };
        let listener = bind(server)?.alpns(vec![ALPN.to_vec()]).bind().await?;
        let dialer = bind(client)?.bind().await?;
        let socket = listener
            .bound_sockets()
            .into_iter()
            .find(|a| a.is_ipv4())
            .unwrap();
        ensure!(socket.ip().is_loopback());
        let addr = EndpointAddr::new(listener.id()).with_ip_addr(socket);
        let (a, b) = timeout(Duration::from_secs(5), async {
            tokio::join!(dialer.connect(addr, ALPN), async {
                listener.accept().await.unwrap().await
            })
        })
        .await?;
        for c in [a.as_ref().ok(), b.as_ref().ok()].into_iter().flatten() {
            ensure!(verified(c));
        }
        let result = (a.is_ok(), b.is_ok());
        dialer.close().await;
        listener.close().await;
        Ok(result)
    }

    #[tokio::test]
    async fn hybrid_required_both_directions() -> Result<()> {
        let strict = || endpoint(presets::Minimal);
        let provider = provider();
        assert_eq!(provider.kx_groups.len(), 1);
        assert_eq!(provider.kx_groups[0].name(), REQUIRED);
        assert!(provider.cipher_suites.iter().all(|c| c.tls13().is_some()));
        assert_eq!(pair(classical(), strict()).await?, (false, false));
        assert_eq!(pair(strict(), classical()).await?, (false, false));
        // Even a permissive transport cannot hand a classical session to the app.
        assert_eq!(
            pair(
                classical().hooks(RequireHybrid),
                classical().hooks(RequireHybrid)
            )
            .await?,
            (false, false)
        );
        Ok(())
    }

    #[tokio::test]
    async fn hybrid_compatible_defaults() -> Result<()> {
        let previous = || Endpoint::builder(presets::Minimal);
        assert_eq!(
            pair(previous(), endpoint(presets::Minimal)).await?,
            (true, true)
        );
        assert_eq!(
            pair(endpoint(presets::Minimal), previous()).await?,
            (true, true)
        );
        Ok(())
    }

    #[tokio::test]
    async fn hybrid_reconnect_loopback_timing() -> Result<()> {
        let local = || endpoint(presets::Minimal).bind_addr("127.0.0.1:0");
        let listener = local()?.alpns(vec![ALPN.to_vec()]).bind().await?;
        let dialer = local()?.bind().await?;
        let addr = EndpointAddr::new(listener.id()).with_ip_addr(
            listener
                .bound_sockets()
                .into_iter()
                .find(|a| a.is_ipv4())
                .unwrap(),
        );
        let mut elapsed = Vec::new();
        for _ in 0..21 {
            let start = Instant::now();
            let (a, b) = timeout(Duration::from_secs(5), async {
                tokio::join!(dialer.connect(addr.clone(), ALPN), async {
                    listener.accept().await.unwrap().await
                })
            })
            .await?;
            let (a, b) = (a?, b?);
            elapsed.push(start.elapsed());
            ensure!(verified(&a) && verified(&b));
            a.close(0u32.into(), b"done");
            timeout(Duration::from_secs(3), b.closed()).await?;
        }
        let first = elapsed.remove(0);
        elapsed.sort();
        println!(
            "Loopback QUIC (both handshakes), first {first:?}, 20 reconnects median {:?}, p95 {:?}",
            (elapsed[9] + elapsed[10]) / 2,
            elapsed[18]
        );
        dialer.close().await;
        listener.close().await;
        Ok(())
    }
}
