use super::{Context, Device, DeviceTrait, HostTrait, Result};
use cpal::platform::DeviceInner;

// Only keep the endpoint ID. Re-enumerate on stream open so reconnects work
// and an absent explicit input never silently switches to another microphone.
#[derive(Clone, Default, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Port {
    id: Option<String>,
    label: String,
}
fn endpoint(device: &Device) -> Option<String> {
    let DeviceInner::Wasapi(wasapi) = device.as_inner();
    wasapi.endpoint_id()
}
impl Port {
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
}
#[derive(Default, Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Routing {
    pub mic: Port,
    pub speaker: Port,
}

#[derive(Default)]
pub struct List {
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
        let label = default
            .and_then(|d| d.name().ok())
            .map(|s| format!("Výchozí · {s}"))
            .unwrap_or_else(|| "Výchozí zařízení Windows".into());
        let mut ports = vec![Port { id: None, label }];
        let mut count = std::collections::BTreeMap::new();
        for device in devices {
            let Some(id) = endpoint(&device) else {
                continue;
            };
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
        let found = ports.iter().position(|p| p.id == selected.id);
        if found.is_none() {
            ports.push(Port {
                id: selected.id.clone(),
                label: format!("Odpojeno · {}", selected.label),
            });
        }
        Ok(Self {
            selected: found.unwrap_or(ports.len() - 1),
            missing: found.is_none(),
            ports,
        })
    }
}
