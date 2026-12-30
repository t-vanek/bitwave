use super::{Context, Device, DeviceTrait, HostTrait, Result};
use cpal::platform::DeviceInner;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum OutputKind {
    Headphones,
    Speakers,
}

impl OutputKind {
    pub(crate) fn detect(device: &Device) -> Self {
        let DeviceInner::Wasapi(wasapi) = device.as_inner();
        Self::classify(wasapi.is_headphones(), || device.name().unwrap_or_default())
    }

    fn classify(headphones: Option<bool>, name: impl FnOnce() -> String) -> Self {
        let headphones = headphones.unwrap_or_else(|| {
            let name = name().to_lowercase();
            [
                "sluchát",
                "sluchat",
                "slúchad",
                "headphone",
                "headset",
                "earbud",
                "earphone",
                "airpods",
                "hands-free",
                "kopfhörer",
                "słuchawk",
                "écouteur",
                "auricular",
                "cuffie",
                "наушник",
                "ヘッドホン",
                "耳机",
            ]
            .iter()
            .any(|word| name.contains(word))
        });
        if headphones {
            Self::Headphones
        } else {
            Self::Speakers
        }
    }
}

// Only keep the endpoint ID. Re-enumerate on stream open so reconnects work
// and an absent explicit input never silently switches to another microphone.
#[derive(Clone, Default, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Port {
    id: Option<String>,
    label: String,
}
pub(super) fn endpoint(device: &Device) -> Option<String> {
    let DeviceInner::Wasapi(wasapi) = device.as_inner();
    wasapi.endpoint_id()
}
impl Port {
    pub(crate) fn id(&self) -> Option<&str> {
        self.id.as_deref()
    }
    pub fn input(&self) -> Result<Device> {
        let host = cpal::default_host();
        if let Some(id) = &self.id {
            return host
                .input_devices()?
                .find(|d| endpoint(d).as_ref() == Some(id))
                .with_context(|| format!("Vybraný mikrofon není dostupný · {}", self.label));
        }
        host.default_input_device()
            .context("Chybí výchozí mikrofon.")
    }
    pub fn output(&self) -> Result<Device> {
        let host = cpal::default_host();
        if let Some(id) = &self.id {
            return host
                .output_devices()?
                .find(|d| endpoint(d).as_ref() == Some(id))
                .with_context(|| format!("Vybraný výstup není dostupný · {}", self.label));
        }
        host.default_output_device()
            .context("Chybí výchozí výstup zvuku.")
    }
    pub fn label(&self) -> &str {
        &self.label
    }
    pub(crate) fn output_kind(&self) -> OutputKind {
        match self.output() {
            Ok(device) => OutputKind::detect(&device),
            Err(_) => OutputKind::classify(None, || self.label.clone()),
        }
    }
}
pub(crate) struct Output {
    pub kind: OutputKind,
    pub id: Option<String>,
}

impl Output {
    pub(crate) fn new(device: &Device) -> Self {
        Self {
            kind: OutputKind::detect(device),
            id: endpoint(device),
        }
    }
}
#[derive(Default, Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Routing {
    pub mic: Port,
    pub speaker: Port,
    pub(crate) auto_headphones: bool,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub(crate) output_icons: std::collections::BTreeMap<String, OutputKind>,
}

#[derive(Default)]
pub struct List {
    pub(crate) default_id: Option<String>,
    pub(crate) kinds: std::collections::BTreeMap<String, OutputKind>,
    pub ports: Vec<Port>,
    pub selected: usize,
    pub missing: bool,
}
impl List {
    pub fn scan(input: bool, selected: &Port) -> Result<Self> {
        let host = cpal::default_host();
        let (default, devices): (Option<Device>, Vec<Device>) = if input {
            (host.default_input_device(), host.input_devices()?.collect())
        } else {
            (
                host.default_output_device(),
                host.output_devices()?.collect(),
            )
        };
        let default_id = default.as_ref().and_then(endpoint);
        let label = default
            .and_then(|d| d.name().ok())
            .map(|s| format!("Výchozí · {s}"))
            .unwrap_or_else(|| "Výchozí zařízení Windows".into());
        let mut ports = vec![Port { id: None, label }];
        let mut kinds = std::collections::BTreeMap::new();
        let mut count = std::collections::BTreeMap::new();
        for device in devices {
            let Some(id) = endpoint(&device) else {
                continue;
            };
            if !input {
                kinds.insert(id.clone(), OutputKind::detect(&device));
            }
            let mut label = device
                .name()
                .unwrap_or_else(|_| "Zařízení bez názvu".into());
            let n = count.entry(label.clone()).or_insert(0);
            *n += 1;
            if *n > 1 {
                label.push_str(&format!(" ({n})"));
            }
            ports.push(Port {
                id: Some(id),
                label,
            });
        }
        let mut list = Self {
            default_id,
            kinds,
            ports,
            ..Self::default()
        };
        list.select(selected);
        Ok(list)
    }

    pub(crate) fn select(&mut self, selected: &Port) {
        if self.missing {
            self.ports.pop();
        }
        let found = self.ports.iter().position(|p| p.id == selected.id);
        if found.is_none() {
            self.ports.push(Port {
                id: selected.id.clone(),
                label: format!("Odpojeno · {}", selected.label),
            });
        }
        self.selected = found.unwrap_or(self.ports.len() - 1);
        self.missing = found.is_none();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_kind_prefers_endpoint_metadata_and_handles_missing_names() {
        use OutputKind::{Headphones, Speakers};
        assert_eq!(OutputKind::classify(Some(true), || panic!()), Headphones);
        assert_eq!(OutputKind::classify(Some(false), || panic!()), Speakers);
        for label in [
            "Výchozí · Sluchátka",
            "USB HEADSET",
            "AirPods Pro",
            "Headphones",
        ] {
            assert_eq!(OutputKind::classify(None, || label.into()), Headphones);
        }
        for label in ["Reproduktory", "HDMI", ""] {
            assert_eq!(OutputKind::classify(None, || label.into()), Speakers);
        }
    }

    #[test]
    #[ignore = "Reads Windows playback endpoint properties without opening a stream"]
    fn windows_default_output_kind() -> Result<()> {
        let device = Port::default().output()?;
        let DeviceInner::Wasapi(wasapi) = device.as_inner();
        println!(
            "Default output: {:?}, driver reports headphones: {:?}",
            OutputKind::detect(&device),
            wasapi.is_headphones()
        );
        Ok(())
    }
}
