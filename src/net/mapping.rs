//! Optional single-port UDP leases on the default private IPv4 gateway.
//! RFC 6887 MAP and RFC 6886. Never map a relay listener or a peer-supplied port.
use super::*;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use tokio::{net::UdpSocket, time::sleep};

struct Request {
    local: Ipv4Addr,
    port: u16,
    nonce: [u8; 12],
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct Lease {
    address: SocketAddr,
    lifetime: u32,
    pcp: bool,
}
impl Request {
    fn packet(&self, pcp: bool, previous: Option<Lease>, seconds: u32) -> Vec<u8> {
        let suggested = previous.map_or(self.port, |l| l.address.port());
        if !pcp {
            return [
                &[0, 1, 0, 0][..],
                &self.port.to_be_bytes(),
                &suggested.to_be_bytes(),
                &seconds.to_be_bytes(),
            ]
            .concat();
        }
        let external = previous.map_or(Ipv6Addr::UNSPECIFIED, |l| match l.address.ip() {
            std::net::IpAddr::V4(ip) => ip.to_ipv6_mapped(),
            std::net::IpAddr::V6(ip) => ip,
        });
        [
            &[2, 1, 0, 0][..],
            &seconds.to_be_bytes(),
            &self.local.to_ipv6_mapped().octets(),
            &self.nonce,
            &[17, 0, 0, 0],
            &self.port.to_be_bytes(),
            &suggested.to_be_bytes(),
            &external.octets(),
        ]
        .concat()
    }
    fn parse(&self, packet: &[u8], pmp: Option<Ipv4Addr>) -> Option<Lease> {
        let (ip, offset, life) = if let Some(ip) = pmp {
            if packet.len() != 16 || packet[..4] != [0, 129, 0, 0] {
                return None;
            }
            (ip, 8, 12)
        } else {
            if packet.len() < 60
                || packet[..4] != [2, 129, 0, 0]
                || packet[24..36] != self.nonce
                || packet[36] != 17
            {
                return None;
            }
            let ip =
                Ipv6Addr::from(<[u8; 16]>::try_from(&packet[44..60]).ok()?).to_ipv4_mapped()?;
            (ip, 40, 4)
        };
        if packet[offset..offset + 2] != self.port.to_be_bytes() {
            return None;
        }
        let port = u16::from_be_bytes(packet[offset + 2..offset + 4].try_into().ok()?);
        let lifetime = u32::from_be_bytes(packet[life..life + 4].try_into().ok()?);
        let address = SocketAddr::from((ip, port));
        (lifetime >= 10 && dht::usable(address)).then_some(Lease {
            address,
            lifetime,
            pcp: pmp.is_none(),
        })
    }
    async fn acquire(&self, s: &UdpSocket, gw: SocketAddr, old: Option<Lease>) -> Result<Lease> {
        if old.is_none_or(|l| l.pcp) {
            let response = exchange(s, gw, &self.packet(true, old, 120)).await;
            if let Ok(data) = response {
                if let Some(lease) = self.parse(&data, None) {
                    return Ok(lease);
                }
                // A policy denial must not trigger a retry in another protocol.
                ensure!(data.starts_with(&[0, 129, 0, 1]) || data.starts_with(&[2, 129, 0, 1]));
            }
            ensure!(old.is_none());
        }
        let data = exchange(s, gw, &[0, 0]).await?;
        ensure!(data.len() == 12 && data[..4] == [0, 128, 0, 0]);
        let ip = Ipv4Addr::from(<[u8; 4]>::try_from(&data[8..])?);
        ensure!(dht::usable(SocketAddr::from((ip, self.port))));
        let data = exchange(s, gw, &self.packet(false, old, 120)).await?;
        self.parse(&data, Some(ip))
            .context("NAT-PMP nevrátil platné mapování")
    }
}
async fn exchange(socket: &UdpSocket, gw: SocketAddr, bytes: &[u8]) -> Result<Vec<u8>> {
    socket.send_to(bytes, gw).await?;
    let mut buf = [0; 1100];
    let (n, from) = timeout(Duration::from_secs(2), socket.recv_from(&mut buf)).await??;
    ensure!(from == gw);
    Ok(buf[..n].to_vec())
}

pub(super) async fn run(
    ep: Endpoint,
    metrics: Arc<crate::metrics::Metrics>,
    mut stop: oneshot::Receiver<()>,
) {
    let Some(bound) = ep.bound_sockets().into_iter().find(|a| a.is_ipv4()) else {
        return;
    };
    let mut monitor = autonet::Monitor::start();
    let status = |value: &str| *metrics.mapping.lock().unwrap() = value.to_owned();
    loop {
        let mut done = false;
        let task = async {
            let Some((local, router)) = tokio::task::spawn_blocking(autonet::gateway)
                .await
                .ok()
                .flatten()
            else {
                return;
            };
            let gw = SocketAddr::from((router, 5351));
            let Ok(socket) = UdpSocket::bind((local, 0)).await else {
                return;
            };
            let req = Request {
                local,
                port: bound.port(),
                nonce: rand::random(),
            };
            let mut active: Option<Lease> = None;
            loop {
                let Ok(next) = req.acquire(&socket, gw, active).await else {
                    if let Some(old) = active {
                        ep.remove_external_addr(&old.address).await;
                    }
                    break;
                };
                if active.is_none_or(|old| old.address != next.address) {
                    if let Some(old) = active {
                        ep.remove_external_addr(&old.address).await;
                    }
                    ep.add_external_addr(next.address).await;
                }
                active = Some(next);
                status(if next.pcp {
                    "PCP · UDP port namapován"
                } else {
                    "NAT-PMP · UDP port namapován"
                });
                let delay = Duration::from_secs((next.lifetime.min(120) / 2) as u64);
                tokio::select! {
                    _=sleep(delay)=>continue,
                    _=monitor.changed()=>{ep.remove_external_addr(&next.address).await;break;}
                    _=&mut stop=>{
                        done=true;
                        let _=socket.send_to(&req.packet(next.pcp,active,0),gw).await;
                        return;
                    }
                }
            }
        };
        task.await;
        if done {
            return;
        }
        status("Mapování UDP není dostupné · další pokus za minutu");
        tokio::select! {_=sleep(Duration::from_secs(60))=>{},_=monitor.changed()=>{},_=&mut stop=>return}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn gateway_fallback_and_bound_port() -> Result<()> {
        let req = Request {
            local: Ipv4Addr::LOCALHOST,
            port: 42123,
            nonce: [5; 12],
        };
        let socket = UdpSocket::bind((req.local, 0)).await?;
        let router = UdpSocket::bind((req.local, 0)).await?;
        let gw = router.local_addr()?;
        let mock = tokio::spawn(async move {
            let mut buf = [0; 128];
            let (n, src) = router.recv_from(&mut buf).await.unwrap();
            assert_eq!(n, 60);
            router
                .send_to(&[0, 129, 0, 1, 0, 0, 0, 0], src)
                .await
                .unwrap();
            let (n, _) = router.recv_from(&mut buf).await.unwrap();
            assert_eq!(n, 2);
            router
                .send_to(&[0, 128, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4], src)
                .await
                .unwrap();
            let (n, _) = router.recv_from(&mut buf).await.unwrap();
            assert_eq!(n, 12);
            let mut resp = vec![0, 129, 0, 0, 0, 0, 0, 0];
            resp.extend(&buf[4..12]);
            router.send_to(&resp, src).await.unwrap();
        });
        let lease = req.acquire(&socket, gw, None).await?;
        mock.await?;
        assert_eq!(lease.address, "1.2.3.4:42123".parse()?);
        assert!(!lease.pcp);
        let mut reply = req.packet(true, Some(lease), 120);
        reply[1] = 129;
        assert!(req.parse(&reply, None).unwrap().pcp);
        reply[24] ^= 1;
        assert!(req.parse(&reply, None).is_none());
        reply[24] ^= 1;
        reply[40] ^= 1;
        assert!(req.parse(&reply, None).is_none());
        Ok(())
    }
}
