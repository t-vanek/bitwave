//! Observe Windows routing changes without sending application data or
//! binding QUIC to a particular NIC. Keep OS routing (including VPNs).
use super::*;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::OnceLock;

// An explicitly empty BitWave setting also takes precedence over its legacy alias.
pub(crate) fn network_env_os(key: &str) -> Option<std::ffi::OsString> {
    std::env::var_os(format!("BITWAVE_{key}")).or_else(|| std::env::var_os(format!("OZVENA_{key}")))
}

pub(crate) fn network_env(key: &str) -> std::result::Result<String, std::env::VarError> {
    network_env_os(key)
        .ok_or(std::env::VarError::NotPresent)?
        .into_string()
        .map_err(std::env::VarError::NotUnicode)
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Options {
    pub stun: String,
    pub bootstrap: String,
    pub mapping: bool,
}
static OPTIONS: std::sync::Mutex<Options> = std::sync::Mutex::new(Options {
    stun: String::new(),
    bootstrap: String::new(),
    mapping: false,
});
pub(crate) fn configure(options: &Options) {
    if !cfg!(test) {
        *OPTIONS.lock().unwrap() = options.clone();
    }
}
pub(super) fn options() -> Options {
    OPTIONS.lock().unwrap().clone()
}
pub(crate) fn bootstrap(raw: &str) -> Result<Vec<std::net::SocketAddrV4>> {
    if raw.trim().is_empty() {
        return Ok(vec![]);
    }
    let list = raw
        .split(',')
        .map(|s| s.trim().parse::<std::net::SocketAddrV4>())
        .collect::<std::result::Result<Vec<_>, _>>()?;
    ensure!(
        list.len() <= 8
            && list.iter().all(|a| a.port() != 0
                && !a.ip().is_unspecified()
                && !a.ip().is_multicast()
                && !a.ip().is_broadcast()),
        "Zkontroluj adresy DHT."
    );
    Ok(list)
}
pub(crate) fn stun(raw: &str) -> Result<Vec<String>> {
    if raw.trim().eq_ignore_ascii_case("off") {
        return Ok(vec![]);
    }
    let list: Vec<_> = raw.split(',').map(|s| s.trim().to_owned()).collect();
    ensure!(
        list.len() <= 4
            && list
                .iter()
                .all(|s| s.contains(':') && volunteer::valid_target(s)),
        "Zkontroluj adresy STUN."
    );
    Ok(list)
}
pub(crate) fn start_seed(raw: &str) -> Result<mainline::Dht> {
    let list = bootstrap(raw)?;
    let mut builder = mainline::Dht::builder();
    builder.server_mode().port(42542);
    if !list.is_empty() {
        builder.bootstrap(&list);
    }
    Ok(builder.build()?)
}
pub(super) fn gateway() -> Option<(Ipv4Addr, Ipv4Addr)> {
    let network = Network::read();
    let adapter = network.0.iter().find(|a| a.primary)?;
    let local = adapter.addresses.iter().find_map(|ip| match ip {
        IpAddr::V4(ip) if ip.is_private() => Some(*ip),
        _ => None,
    })?;
    let gateway = adapter.gateways.iter().find_map(|ip| match ip {
        IpAddr::V4(ip) if ip.is_private() && *ip != local => Some(*ip),
        _ => None,
    })?;
    Some((local, gateway))
}

// Read the OS hint only as a signal to refresh. A LAN or private relay
// may work even when Windows reports no Internet access.
fn connectivity() -> Option<i32> {
    use windows_sys::Win32::{
        NetworkManagement::IpHelper::GetNetworkConnectivityHint,
        Networking::WinSock::NL_NETWORK_CONNECTIVITY_HINT,
    };
    let mut hint = NL_NETWORK_CONNECTIVITY_HINT::default();
    // SAFETY: the OS writes to this local structure only during the call.
    (unsafe { GetNetworkConnectivityHint(&mut hint) } == 0).then_some(hint.ConnectivityLevel)
}

fn resume_count() -> u32 {
    unsafe extern "C" {
        fn wr_resume_count() -> u32;
    }
    // SAFETY: an atomic counter in the Win32 bridge, no window handles or callbacks.
    unsafe { wr_resume_count() }
}

#[derive(Default)]
struct Reading {
    generation: u64,
    network: Option<Network>,
    level: Option<i32>,
}
impl Reading {
    fn update(&mut self, network: Network, level: Option<i32>, woke: bool) -> bool {
        let changed = self.level.is_some() && level.is_some() && self.level != level;
        self.level = level.or(self.level);
        if !woke && !changed && self.network.as_ref() == Some(&network) {
            return false;
        }
        if self.network.is_some() {
            self.generation = self.generation.wrapping_add(1);
        }
        self.network = Some(network);
        true
    }
}
static BUS: OnceLock<watch::Sender<Reading>> = OnceLock::new();
pub(super) fn generation() -> u64 {
    BUS.get().map_or(0, |bus| bus.borrow().generation)
}

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Adapter {
    primary: bool,
    index: u32,
    name: String,
    addresses: Vec<IpAddr>,
    gateways: Vec<IpAddr>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Network(Vec<Adapter>);

impl Network {
    fn read() -> Self {
        let mut routes = vec![];
        for nic in netdev::get_interfaces() {
            if !nic.is_up() || nic.is_loopback() {
                continue;
            }
            let mut addresses: Vec<_> = nic
                .ipv4
                .iter()
                .map(|a| IpAddr::V4(a.addr()))
                .chain(nic.ipv6.iter().map(|a| IpAddr::V6(a.addr())))
                .filter(|a| !a.is_unspecified() && !a.is_loopback() && !a.is_multicast())
                .collect();
            if addresses.is_empty() {
                continue;
            }
            addresses.sort_unstable();
            let mut gateways = vec![];
            if let Some(g) = nic.gateway {
                gateways.extend(g.ipv4.into_iter().map(IpAddr::V4));
                gateways.extend(g.ipv6.into_iter().map(IpAddr::V6));
                gateways.sort_unstable();
            }
            routes.push(Adapter {
                primary: nic.default,
                index: nic.index,
                name: nic.friendly_name.unwrap_or(nic.name),
                addresses,
                gateways,
            });
        }
        routes.sort_unstable();
        Self(routes)
    }
    fn preferred(&self) -> Option<&Adapter> {
        self.0
            .iter()
            .find(|a| a.primary)
            .or_else(|| self.0.iter().find(|a| !a.gateways.is_empty()))
            .or_else(|| self.0.first())
    }
    fn describe(&self) -> String {
        let Some(nic) = self.preferred() else {
            return "Bez aktivního adaptéru · čekám na síť".into();
        };
        let mut lines = vec![nic.name.clone()];
        if let Some(ip) = nic.addresses.iter().find_map(|ip| {
            if let IpAddr::V4(a) = ip {
                Some(*a)
            } else {
                None
            }
        }) {
            lines.push(
                if ip.is_private() {
                    "Privátní IPv4"
                } else if shared(ip) {
                    "IPv4 ve sdíleném rozsahu"
                } else if ip.is_link_local() {
                    "Lokální IPv4"
                } else if dht::usable((ip, 1).into()) {
                    "Veřejná IPv4"
                } else {
                    "IPv4"
                }
                .into(),
            );
        }
        if nic
            .addresses
            .iter()
            .any(|a| a.is_ipv6() && dht::usable((*a, 1).into()))
        {
            lines.push("Globální IPv6".into());
        } else if nic.addresses.iter().any(IpAddr::is_ipv6) {
            lines.push("Lokální IPv6".into());
        }
        if self.0.iter().all(|n| !n.primary && n.gateways.is_empty()) {
            lines.push("Bez zjištěné brány".into());
        }
        lines.join(" · ")
    }
}
pub(super) fn shared(ip: Ipv4Addr) -> bool {
    let [first, second, ..] = ip.octets();
    first == 100 && (64..=127).contains(&second)
}

pub(crate) struct Monitor(watch::Receiver<Reading>, u64);
impl Monitor {
    pub(crate) fn start() -> Self {
        let tx = BUS.get_or_init(|| {
            let (tx, _) = watch::channel(Reading::default());
            if !cfg!(test) {
                let feed = tx.clone();
                let _ = std::thread::Builder::new()
                    .name("network-config".into())
                    .spawn(move || {
                        let mut last = std::time::SystemTime::now();
                        let mut resumes = resume_count();
                        loop {
                            let count = resume_count();
                            let woke = count != resumes
                                || last
                                    .elapsed()
                                    .is_ok_and(|wait| wait > Duration::from_secs(12));
                            resumes = count;
                            last = std::time::SystemTime::now();
                            if feed.receiver_count() > 0 || feed.borrow().network.is_none() {
                                let next = Network::read();
                                let level = connectivity();
                                feed.send_if_modified(|r| r.update(next, level, woke));
                            }
                            std::thread::park_timeout(Duration::from_secs(4));
                        }
                    });
            }
            tx
        });
        let current = generation();
        Self(tx.subscribe(), current)
    }
    pub(crate) fn summary(&self) -> String {
        self.0
            .borrow()
            .network
            .as_ref()
            .map(Network::describe)
            .unwrap_or_else(|| "Zjišťuji síťové adaptéry…".into())
    }
    pub(super) async fn changed(&mut self) {
        loop {
            let current = self.0.borrow_and_update().generation;
            if self.1 != current {
                self.1 = current;
                return;
            }
            if self.0.changed().await.is_err() {
                std::future::pending::<()>().await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(ip: Ipv4Addr) -> Network {
        Network(vec![Adapter {
            primary: true,
            index: 3,
            name: "Wi-Fi".into(),
            addresses: vec![ip.into()],
            ..Default::default()
        }])
    }
    #[test]
    fn describe_default_without_exposing_addresses() {
        let mut n = sample(Ipv4Addr::new(192, 168, 0, 2));
        n.0.insert(
            0,
            Adapter {
                name: "Virtual".into(),
                ..Default::default()
            },
        );
        assert_eq!(n.describe(), "Wi-Fi · Privátní IPv4");
        assert!(
            sample(Ipv4Addr::new(100, 64, 0, 1))
                .describe()
                .contains("sdíleném")
        );
        assert!(!shared(Ipv4Addr::new(100, 128, 0, 1)));
        assert!(Network::default().describe().contains("Bez aktivního"));
        assert!(!Network::read().describe().is_empty());
    }
    #[tokio::test]
    async fn internet_changes_and_short_sleep_reach_all_rooms_without_ip_change() {
        let n = sample(Ipv4Addr::new(192, 168, 1, 2));
        let (tx, rx) = watch::channel(Reading::default());
        let mut a = Monitor(rx, 0);
        let mut b = Monitor(tx.subscribe(), 0);
        let update = |level, woke| tx.send_if_modified(|r| r.update(n.clone(), level, woke));
        assert!(update(Some(3), false));
        assert!(!update(None, false));
        for (generation, level, woke) in [(1, 2, false), (2, 3, false), (3, 3, true)] {
            assert!(update(Some(level), woke));
            for m in [&mut a, &mut b] {
                timeout(Duration::from_secs(1), m.changed()).await.unwrap();
                assert_eq!(m.1, generation);
            }
            assert!(!update(Some(level), false));
        }
    }

    #[tokio::test]
    async fn disconnect_and_return() {
        let n = sample(Ipv4Addr::new(10, 0, 0, 2));
        let (tx, rx) = watch::channel(Reading::default());
        let mut mon = Monitor(rx, 0);
        tx.send_if_modified(|r| r.update(n.clone(), None, false));
        assert!(!tx.send_if_modified(|r| r.update(n.clone(), None, false)));
        assert!(
            timeout(Duration::from_millis(10), mon.changed())
                .await
                .is_err()
        );
        tx.send_if_modified(|r| r.update(Network::default(), None, false));
        timeout(Duration::from_secs(1), mon.changed())
            .await
            .unwrap();
        assert!(mon.summary().contains("Bez aktivního"));
        tx.send_if_modified(|r| r.update(n, None, false));
        timeout(Duration::from_secs(1), mon.changed())
            .await
            .unwrap();
        assert!(mon.summary().contains("Wi-Fi"));
    }
}

#[test]
fn local_discovery_configuration() {
    assert_eq!(stun("a.example:3478, 192.168.1.2:3478").unwrap().len(), 2);
    assert!(stun("off").unwrap().is_empty());
    assert!(stun("a:0").is_err());
    assert!(bootstrap("224.0.0.1:45").is_err());
    assert!(bootstrap("1.2.3.4:42542,5.6.7.8:6881").is_ok());
}
