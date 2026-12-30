use super::*;
use std::net::Ipv4Addr;
use tokio::net::UdpSocket;

async fn local() -> Result<UdpSocket> {
    Ok(UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await?)
}

// STUN reports a translated port, never the machine's private one.
async fn behind_nat(public: SocketAddr) -> Result<(Directory, Endpoint, SocketAddr)> {
    let server = local().await?;
    let path = punch::Path::start(server.local_addr()?.to_string()).await?;
    let ep = endpoint(Some(&path)).await?;
    let mut request = [0; 32];
    let (n, private) = timeout(Duration::from_secs(3), server.recv_from(&mut request)).await??;
    ensure!(n == 20 && request[..8] == [0, 1, 0, 0, 33, 18, 164, 66]);
    ensure!(public.port() != private.port());
    let mut reply = vec![1, 1, 0, 12];
    reply.extend_from_slice(&request[4..20]);
    reply.extend_from_slice(&[0, 32, 0, 8, 0, 1]);
    reply.extend_from_slice(&(public.port() ^ 0x2112).to_be_bytes());
    reply.extend_from_slice(&(u32::from(Ipv4Addr::LOCALHOST) ^ 0x2112a442).to_be_bytes());
    let mut invalid = reply.clone();
    invalid[9] ^= 1;
    server.send_to(&invalid, private).await?;
    local().await?.send_to(&reply, private).await?;
    sleep(Duration::from_millis(75)).await;
    assert_eq!(path.public(), None);
    server.send_to(&reply, private).await?;
    timeout(Duration::from_secs(2), async {
        while path.public() != Some(public) {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await?;
    tokio::spawn(async move {
        let mut query = [0; 32];
        while let Ok((20, src)) = server.recv_from(&mut query).await {
            reply[8..20].copy_from_slice(&query[8..20]);
            let _ = server.send_to(&reply, src).await;
        }
    });
    Ok((Directory(Default::default(), Some(path)), ep, private))
}

#[tokio::test]
async fn restricted_nat_dht_to_quic() -> Result<()> {
    let network = mainline::Testnet::builder(10).build()?;
    let node = || -> Result<AsyncDht> {
        Ok(Dht::builder()
            .bootstrap(&network.bootstrap)
            .bind_address(Ipv4Addr::LOCALHOST)
            .port(0)
            .build()?
            .as_async())
    };
    let (a, b) = (local().await?, local().await?);
    let (pa, pb) = (a.local_addr()?, b.local_addr()?);
    let (host, source, inside_a) = behind_nat(pa).await?;
    let (client, visitor, inside_b) = behind_nat(pb).await?;
    host.0.lock().await.node = Some(Arc::new(node()?));
    client.0.lock().await.node = Some(Arc::new(node()?));
    // Each gateway rewrites the source and drops all packets from the
    // other mapping until its own private side has sent to that exact peer.
    let (tx, mut rx) = mpsc::channel(16);
    let gates = tokio::spawn(async move {
        let (mut left, mut right) = (false, false);
        let (mut x, mut y) = ([0u8; 65536], [0u8; 65536]);
        loop {
            tokio::select! {
                Ok((n,src))=a.recv_from(&mut x)=>{
                    assert_eq!(src,inside_b);
                    right=true;
                    if left {b.send_to(&x[..n],inside_a).await.unwrap();}
                    else {let _=tx.try_send(());}
                },
                Ok((n,src))=b.recv_from(&mut y)=>{
                    assert_eq!(src,inside_a);
                    left=true;
                    if right {a.send_to(&y[..n],inside_b).await.unwrap();}
                }
            }
        }
    });
    let key = rand::random();
    // The usual IP candidate also exists but cannot receive inbound traffic.
    let dead = local().await?;
    let route_a = punch::route(source.id(), pa).with_ip_addr(dead.local_addr()?);
    host.put(
        &key,
        0,
        &EndpointAddr::new(source.id()).with_ip_addr(dead.local_addr()?),
    )
    .await?;
    let contacts = continuity::Roster {
        addresses: vec![route_a.clone()],
        capacity: RoomCapacity::default(),
    };
    let (_live, roster) = watch::channel(contacts.clone());
    let (events, progress) = stdq::sync_channel(12);
    let host_ep = source.clone();
    let service =
        tokio::spawn(async move { host.serve_nat(&host_ep, &key, roster, &events).await });
    tokio::task::spawn_blocking(move || -> Result<()> {
        // serve_nat schedules a fresh PUT after a transient write failure.
        // Allow one scheduled retry, but require confirmation and the actual
        // peer-side read below before testing the direct QUIC connection.
        let next_status = |wait| -> Result<String> {
            match progress.recv_timeout(wait)? {
                Output::Nat(text) => Ok(text),
                _ => bail!("missing NAT event"),
            }
        };
        let mut text = next_status(Duration::from_secs(18))?;
        if text.contains("zápis do DHT zopakuji") {
            eprintln!("Waiting for the scheduled NAT record retry");
            text = next_status(Duration::from_secs(32))?;
        }
        ensure!(text.contains("kontakt v DHT"), "{text}");
        Ok(())
    })
    .await??;
    assert!(client.has_nat_record(&key).await);
    // One-sided QUIC cannot pass these filters.
    client.punch_peer(&route_a);
    timeout(Duration::from_secs(1), rx.recv())
        .await?
        .context("no blocked UDP packet")?;
    let accept = async {
        let conn = source.accept().await.context("closed")?.await?;
        ensure!(conn.alpn() == PROTOCOL);
        continuity::answer(conn, key, contacts).await?;
        let conn = source.accept().await.context("closed")?.await?;
        ensure!(conn.alpn() == ALPN);
        let (mut tx, mut rx) = conn.accept_bi().await?;
        let msg: String = read(&mut rx).await?;
        ensure!(msg == "přímé spojení");
        write(&mut tx, &42u32).await?;
        tx.finish()?;
        let _ = tx.stopped().await;
        Ok::<_, anyhow::Error>(())
    };
    let join = async {
        let list = client
            .find(&visitor, Arc::new(Ticket(key, Route::Dht)), true)
            .await?
            .addresses;
        ensure!(list.as_slice() == std::slice::from_ref(&route_a));
        let conn = visitor.connect(list[0].clone(), ALPN).await?;
        let (mut tx, mut rx) = conn.open_bi().await?;
        write(&mut tx, &"přímé spojení").await?;
        ensure!(read::<u32>(&mut rx).await? == 42);
        Ok::<_, anyhow::Error>(())
    };
    timeout(Duration::from_secs(35), async {
        tokio::try_join!(join, accept)
    })
    .await??;
    assert_eq!(
        visitor.addr().relay_urls().count() + source.addr().relay_urls().count(),
        0
    );
    println!(
        "Two translated ports, first inbound blocked, DHT callback, QUIC discovery and message OK"
    );
    gates.abort();
    service.abort();
    visitor.close().await;
    source.close().await;
    Ok(())
}

#[tokio::test]
#[ignore = "STUN Binding only, no room or DHT write"]
async fn public_stun_only() -> Result<()> {
    let path = punch::Path::start("stun.cloudflare.com:3478".into()).await?;
    let ep = endpoint(Some(&path)).await?;
    timeout(Duration::from_secs(15), async {
        while path.public().is_none() {
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await?;
    ensure!(ep.addr().relay_urls().next().is_none());
    println!("Public STUN mapped the QUIC transport socket; no room announced.");
    ep.close().await;
    Ok(())
}

#[tokio::test]
async fn remap_after_network_change() -> Result<()> {
    let server = local().await?;
    let path = punch::Path::start(server.local_addr()?.to_string()).await?;
    let ep = endpoint(Some(&path)).await?;
    let directory = Directory(Default::default(), Some(path.clone()));
    let mut previous = Vec::new();
    let mut socket = None;
    for port in [40121u16, 50121u16] {
        let mut buf = [0; 32];
        let (n, from) = timeout(Duration::from_secs(3), server.recv_from(&mut buf)).await??;
        ensure!(n == 20);
        assert_eq!(*socket.get_or_insert(from), from);
        if !previous.is_empty() {
            server.send_to(&previous, from).await?;
            sleep(Duration::from_millis(40)).await;
            assert_eq!(path.public(), None);
        }
        let mut reply = vec![1, 1, 0, 12];
        reply.extend_from_slice(&buf[4..20]);
        reply.extend_from_slice(&[0, 32, 0, 8, 0, 1]);
        reply.extend_from_slice(&(port ^ 0x2112).to_be_bytes());
        reply.extend_from_slice(&(u32::from(Ipv4Addr::LOCALHOST) ^ 0x2112a442).to_be_bytes());
        server.send_to(&reply, from).await?;
        let public = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        timeout(Duration::from_secs(2), async {
            while path.public() != Some(public) {
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await?;
        assert_eq!(punch::mapped(&directory.address(&ep)), Some(public));
        if previous.is_empty() {
            directory.refresh();
            assert_eq!(path.public(), None);
            assert_eq!(punch::mapped(&directory.address(&ep)), None);
        }
        previous = reply;
    }
    ep.close().await;
    Ok(())
}

#[tokio::test]
async fn stun_tries_second_server() -> Result<()> {
    let first = local().await?;
    let second = local().await?;
    let path = punch::Path::servers(vec![
        first.local_addr()?.to_string(),
        second.local_addr()?.to_string(),
    ])
    .await?;
    let _ep = endpoint(Some(&path)).await?;
    let mut packet = [0; 32];
    let (_, source) = timeout(Duration::from_secs(3), first.recv_from(&mut packet)).await??;
    let (n, from) = timeout(Duration::from_secs(9), second.recv_from(&mut packet)).await??;
    ensure!(n == 20 && source == from);
    let mut reply = vec![1, 1, 0, 12];
    reply.extend_from_slice(&packet[4..20]);
    reply.extend_from_slice(&[0, 32, 0, 8, 0, 1]);
    reply.extend_from_slice(&(42123u16 ^ 0x2112).to_be_bytes());
    reply.extend_from_slice(&(u32::from(Ipv4Addr::LOCALHOST) ^ 0x2112a442).to_be_bytes());
    second.send_to(&reply, from).await?;
    timeout(Duration::from_secs(2), async {
        while path.public() != Some(SocketAddr::from((Ipv4Addr::LOCALHOST, 42123))) {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await?;
    Ok(())
}
