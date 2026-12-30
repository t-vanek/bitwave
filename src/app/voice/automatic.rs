use super::*;
use std::collections::{BTreeMap, BTreeSet};

fn container(id: &str) -> Option<[u8; 16]> {
    unsafe extern "C" {
        fn bw_audio_container(id: *const u16, group: *mut u8) -> bool;
    }
    let wide = id.encode_utf16().chain([0]).collect::<Vec<_>>();
    let mut group = [0; 16];
    // SAFETY: the terminated ID and the 16-byte GUID buffer outlive the call.
    unsafe { bw_audio_container(wide.as_ptr(), group.as_mut_ptr()) }.then_some(group)
}

#[derive(Default)]
pub(super) struct Snapshot {
    mic: List,
    mic_scan_failed: bool,
    speakers: List,
    catalog: connection::Catalog,
    groups: BTreeMap<String, [u8; 16]>,
    receivers: BTreeMap<String, Link>,
}

impl Snapshot {
    // With automatic switching off, inspect only the active receiver. The
    // Windows default is allowed to change while we wait for the original ID.
    pub(super) fn selected(id: &str, link: Link) -> Option<Self> {
        let mut sample = Self {
            speakers: List::scan(false, &Port::default()).ok()?,
            ..Default::default()
        };
        if link.radio_receiver() {
            sample.receivers.insert(id.to_owned(), link);
        }
        Some(sample)
    }

    // Runs on the same worker as the battery monitor, never on a sound callback.
    pub(super) fn scan(ids: &[Option<String>; 2], pair: [Link; 2]) -> Option<Self> {
        // A broken capture driver must not suppress a confirmed output loss.
        let mic = List::scan(true, &Port::default());
        let mut sample = Self {
            speakers: List::scan(false, &Port::default()).ok()?,
            mic_scan_failed: mic.is_err(),
            mic: mic.unwrap_or_default(),
            ..Default::default()
        };
        sample.catalog.scan(&sample.mic, &sample.speakers);
        for id in sample
            .mic
            .ports
            .iter()
            .chain(&sample.speakers.ports)
            .filter_map(Port::id)
        {
            if let Some(group) = container(id) {
                sample.groups.insert(id.to_owned(), group);
            }
        }
        let mut queried = BTreeMap::new();
        for (id, link) in ids.iter().zip(pair) {
            if let Some(group) = id.as_ref().and_then(|id| sample.groups.get(id))
                && link.radio_receiver()
            {
                queried.insert(*group, link);
            }
        }
        for id in sample.speakers.ports.iter().filter_map(Port::id) {
            if !sample.catalog.get(id).radio_receiver() {
                continue;
            }
            let link = if let Some(group) = sample.groups.get(id) {
                *queried
                    .entry(*group)
                    .or_insert_with(|| connection::inspect(&[None, Some(id.to_owned())])[1])
            } else {
                // A receiver without its interface metadata is still unconfirmed.
                sample.catalog.get(id)
            };
            sample.receivers.insert(id.to_owned(), link);
        }
        Some(sample)
    }

    fn paired_input(&self, output: &str) -> Option<&Port> {
        let group = self.groups.get(output)?;
        let mut matched = self
            .mic
            .ports
            .iter()
            .filter(|p| p.id().and_then(|id| self.groups.get(id)) == Some(group));
        let first = matched.next()?;
        if matched.next().is_none() {
            return Some(first);
        }
        let default = self.mic.default_id.as_deref()?;
        self.mic
            .ports
            .iter()
            .find(|p| p.id() == Some(default) && self.groups.get(default) == Some(group))
    }

    fn headphone(&self, id: &str, ports: &crate::audio::Routing) -> bool {
        if let Some(kind) = ports.output_icons.get(id) {
            return *kind == OutputKind::Headphones;
        }
        self.catalog.get(id).is_headset()
            || self.speakers.kinds.get(id) == Some(&OutputKind::Headphones)
    }
}

// Transient choices never overwrite the user's saved Windows default or manual ports.
#[derive(Default)]
pub(in crate::app) struct AutoAudio {
    output: Option<Port>,
    mic: Option<Port>,
    previous: Option<BTreeSet<String>>,
    pair_pending: bool,
    manual_selection: bool,
    retry: Option<String>,
}

impl AutoAudio {
    pub(super) fn waiting_id(&self) -> Option<&str> {
        self.retry.as_deref()
    }

    pub(in crate::app) fn port<'a>(&'a self, saved: &'a Port) -> &'a Port {
        self.output.as_ref().unwrap_or(saved)
    }

    pub(in crate::app) fn input<'a>(&'a self, saved: &'a Port) -> &'a Port {
        self.mic.as_ref().unwrap_or(saved)
    }

    pub(super) fn manual_input(&mut self) {
        self.mic = None;
        self.pair_pending = false;
    }

    pub(super) fn manual(&mut self) {
        self.output = None;
        self.retry = None;
        self.manual_selection = true;
        self.pair_pending = false;
    }

    fn choose(
        &mut self,
        snapshot: &Snapshot,
        ports: &crate::audio::Routing,
        current: Option<&str>,
    ) -> Option<Port> {
        let default = snapshot.speakers.default_id.as_deref();
        let available = snapshot.speakers.ports.iter().filter(|p| {
            p.id().is_some_and(|id| {
                snapshot.headphone(id, ports)
                    && snapshot
                        .receivers
                        .get(id)
                        .is_none_or(|link| link.battery().is_some())
            })
        });
        let mut now: BTreeSet<_> = available
            .clone()
            .filter_map(|p| p.id().map(str::to_owned))
            .collect();
        // A missing battery reply is neither a disconnect nor a fresh arrival.
        // Preserve the last confirmed state until we have a positive signal.
        if let Some(previous) = &self.previous {
            for (id, link) in &snapshot.receivers {
                if !link.offline() && previous.contains(id) && snapshot.headphone(id, ports) {
                    now.insert(id.clone());
                }
            }
        }
        let before = self.previous.replace(now);
        let fresh = available.clone().filter(|port| {
            before.as_ref().map_or(!self.manual_selection, |set| {
                !set.contains(port.id().unwrap())
            })
        });
        let wanted = self.retry.as_deref().or(current);
        // Prefer a returning device, then the new Windows default. Do not select
        // an arbitrary second pair when the active headset disappears.
        let candidate = fresh
            .filter(|port| {
                before.is_some() || self.retry.as_deref().is_none_or(|id| port.id() == Some(id))
            })
            .max_by_key(|port| (port.id() == wanted, port.id() == default));
        if let Some(port) = candidate {
            return Some(port.clone());
        }
        if let Some(id) = self.retry.as_deref() {
            return snapshot
                .speakers
                .ports
                .iter()
                .find(|p| {
                    p.id() == Some(id)
                        && snapshot
                            .receivers
                            .get(id)
                            .is_none_or(|l| l.battery().is_some())
                })
                .cloned();
        }
        None
    }
}

impl BitWave {
    pub(in crate::app) fn can_recover_audio(&self) -> bool {
        self.ports.auto_headphones
            || self.voice_settings.waiting_for_output()
            || self.live_output().is_some_and(|output| {
                output.id.is_some() && self.listening().kind == OutputKind::Headphones
            })
    }

    pub(in crate::app) fn playback_port(&self) -> &Port {
        self.auto_audio.port(&self.ports.speaker)
    }

    fn silence_input_for_switch(&mut self) {
        self.keys.blocked = true;
        // Also clear any deferred restore from a suspended native window.
        if let Some(call) = self.social.audio.as_mut().or(self.call.as_mut()) {
            call.take_interrupted_mic();
        }
        self.stop_mic();
    }

    pub(in crate::app) fn wait_for_audio(&mut self) {
        if !self.voice_settings.waiting_for_output() {
            self.auto_audio.retry = self.output_id().map(str::to_owned);
            self.voice_settings.wait_for_output(true);
            self.silence_input_for_switch();
            self.voice.links.refresh();
        }
    }

    pub(in crate::app) fn recover_call_devices(&mut self, direct: bool) {
        let Some(call) = (if direct {
            &self.social.audio
        } else {
            &self.call
        }) else {
            return;
        };
        if call.output_error().is_some() {
            self.wait_for_audio();
        } else if call.input_error().is_some() {
            self.silence_input_for_switch();
            self.voice.message = "Mikrofon není dostupný. Po připojení ho znovu zapni.".into();
        }
    }

    pub(super) fn apply_devices(&mut self, mut sample: Snapshot) {
        let current = self
            .auto_audio
            .waiting_id()
            .or_else(|| self.output_id())
            .map(str::to_owned);
        if let Some(id) = current.as_deref()
            && (!sample.speakers.kinds.contains_key(id)
                || sample.receivers.get(id).is_some_and(|l| l.offline()))
        {
            self.wait_for_audio();
        }
        if !self.ports.auto_headphones {
            // A manual route must never jump to another output or change the
            // saved microphone just because Windows chose a different default.
            if let Some(id) = self.auto_audio.waiting_id()
                && let Some(port) = sample.speakers.ports.iter().find(|p| p.id() == Some(id))
                && sample
                    .receivers
                    .get(id)
                    .is_none_or(|link| link.battery().is_some())
            {
                match self.route_output(port) {
                    Ok(()) => {
                        self.silence_input_for_switch();
                        // Keep subsequent streams on the recovered endpoint too.
                        // Windows may still have the speakers set as its default.
                        self.auto_audio.output = Some(port.clone());
                        sample.speakers.select(self.playback_port());
                        self.voice.speakers = sample.speakers;
                        self.auto_audio.retry = None;
                        self.voice_settings.wait_for_output(false);
                        self.voice.message.clear();
                    }
                    Err(error) => self.voice.message = format!("Poslech nelze obnovit. {error}"),
                }
            }
            return;
        }
        let next = self
            .auto_audio
            .choose(&sample, &self.ports, current.as_deref());
        if let Some(port) = next {
            let changed = port.id() != current.as_deref()
                || self.voice_settings.waiting_for_output()
                || self.auto_audio.retry.is_some();
            let headset = port
                .id()
                .is_some_and(|id| sample.headphone(id, &self.ports));
            if changed || headset {
                self.silence_input_for_switch();
            }
            if changed && let Err(error) = self.route_output(&port) {
                self.voice_settings.wait_for_output(true);
                self.auto_audio.retry = port.id().map(str::to_owned);
                self.voice.message = format!("Výstup nelze přepnout. {error}");
            } else {
                self.auto_audio.output = Some(port);
                self.auto_audio.retry = None;
                self.auto_audio.pair_pending = headset;
                self.auto_audio.mic = None;
                self.voice_settings.wait_for_output(false);
                self.voice.message.clear();
            }
        }
        if self.auto_audio.pair_pending
            && !self.voice_settings.waiting_for_output()
            && let Some(input) = self
                .auto_audio
                .output
                .as_ref()
                .and_then(Port::id)
                .and_then(|id| sample.paired_input(id))
        {
            self.silence_input_for_switch();
            self.auto_audio.mic = Some(input.clone());
            self.auto_audio.pair_pending = false;
            self.voice.input_mute = DeviceMute::default();
            self.voice.links.info[0] = Link::default();
            self.voice.links.refresh();
        }
        if !sample.mic_scan_failed {
            sample.mic.select(self.auto_audio.input(&self.ports.mic));
            self.voice.mic = sample.mic;
        }
        sample.speakers.select(self.playback_port());
        self.voice.speakers = sample.speakers;
        self.voice.catalog = sample.catalog;
    }

    pub(super) fn automatic_options(&mut self, ui: &mut Ui, active: bool) {
        settings_ui::card(ui, |ui| {
            let mut enabled = self.ports.auto_headphones;
            ui.add_enabled_ui(!active, |ui| {
                settings_ui::switch(ui, &mut enabled, "Automaticky přepínat na sluchátka");
            });
            settings_ui::hint(
                ui,
                if enabled {
                    "Po připojení se vyberou sluchátka a jejich mikrofon zůstane ztlumený. Při odpojení se poslech pozastaví. Po návratu se obnoví bez zapnutí mikrofonu."
                } else {
                    "Při odpojení sluchátek během hovoru se poslech pozastaví i při ručním výběru. Obnoví se až po návratu stejných sluchátek nebo po ruční volbě jiného výstupu. Mikrofon zůstane vypnutý."
                },
            );
            if self.ports.auto_headphones && self.auto_audio.pair_pending {
                settings_ui::hint(
                    ui,
                    "Mikrofon sluchátek zatím nelze jednoznačně určit. Můžeš ho vybrat ručně.",
                );
            }
            if enabled != self.ports.auto_headphones {
                if self.voice_settings.waiting_for_output() {
                    // Changing the policy is not permission to resume on the
                    // current Windows default. Keep the pending endpoint.
                    self.auto_audio.previous = None;
                    self.auto_audio.pair_pending = false;
                    self.auto_audio.manual_selection = false;
                    if !enabled {
                        self.auto_audio.manual_input();
                        self.auto_audio.output = None;
                    }
                } else if !enabled {
                    if let Err(error) = self.route_output(&self.ports.speaker.clone()) {
                        self.voice.message = format!("Původní výstup není dostupný. {error}");
                        return;
                    }
                    if self.auto_audio.mic.is_some() {
                        self.silence_input_for_switch();
                    }
                    self.auto_audio = AutoAudio::default();
                } else {
                    self.auto_audio = AutoAudio::default();
                }
                self.ports.auto_headphones = enabled;
                self.scan_audio();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn port(id: &str) -> Port {
        serde_json::from_value(serde_json::json!({"id": id, "label": "USB"})).unwrap()
    }

    fn devices(receiver: Option<Link>) -> Snapshot {
        let mut sample = Snapshot::default();
        sample.speakers.default_id = Some("desk".into());
        sample.speakers.ports = vec![Port::default(), port("desk")];
        sample
            .speakers
            .kinds
            .insert("desk".into(), OutputKind::Speakers);
        sample.mic.ports = vec![Port::default(), port("unrelated")];
        sample.groups.insert("unrelated".into(), [1; 16]);
        if let Some(link) = receiver {
            sample.speakers.ports.push(port("headset"));
            sample
                .speakers
                .kinds
                .insert("headset".into(), OutputKind::Headphones);
            sample.mic.ports.push(port("headset-mic"));
            sample.groups.insert("headset".into(), [2; 16]);
            sample.groups.insert("headset-mic".into(), [2; 16]);
            sample.receivers.insert("headset".into(), link);
        }
        sample
    }

    #[test]
    fn headphone_disconnect_without_switching_waits_for_the_original_output() {
        let mut app = BitWave::default();
        app.ports.mic = port("unrelated");
        app.voice.output_mute.resolved = Some("headset".into());
        app.voice_settings.volume.store(38, Ordering::Relaxed);
        let saved = app.ports.clone();
        for absent in [Some(Link::disconnected()), None] {
            app.voice.output_mute.resolved = Some("headset".into());
            app.keys.blocked = false;
            app.apply_devices(devices(absent));
            assert!(app.keys.blocked && app.voice_settings.waiting_for_output());
            assert_eq!(app.voice_settings.output_gain(), 0.);
            app.voice.output_mute.resolved = Some("desk".into());
            let mut other = devices(None);
            other.speakers.ports.push(port("second"));
            other
                .speakers
                .kinds
                .insert("second".into(), OutputKind::Headphones);
            app.apply_devices(other);
            assert_eq!(app.auto_audio.waiting_id(), Some("headset"));
            app.apply_devices(devices(Some(Link::radio(255))));
            assert!(app.voice_settings.waiting_for_output());
            app.apply_devices(devices(Some(Link::radio(51))));
            assert_eq!(app.voice_settings.output_gain(), 0.38);
            assert!(!app.voice_settings.waiting_for_output());
            assert!(!app.active_mic() && app.keys.blocked);
            assert!(app.auto_audio.mic.is_none());
            assert_eq!(app.playback_port().id(), Some("headset"));
            assert_eq!(app.voice.speakers.default_id.as_deref(), Some("desk"));
            assert_eq!(app.voice.speakers.ports[app.voice.speakers.selected].id(), Some("headset"));
            assert_eq!(app.ports, saved);
        }
        app.set_speaker(0).unwrap();
        assert_eq!(app.playback_port().id(), None);
    }

    #[test]
    fn headphone_disconnect_respects_mute_during_pause_and_ignores_missing_charge() {
        let mut app = BitWave::default();
        app.ports.speaker = port("headset");
        app.apply_devices(devices(Some(Link::radio(255))));
        assert!(!app.voice_settings.waiting_for_output());
        app.apply_devices(devices(Some(Link::disconnected())));
        app.voice_settings.set_silent(true);
        app.apply_devices(devices(Some(Link::radio(0))));
        assert!(!app.voice_settings.waiting_for_output());
        assert!(app.voice_settings.silent());
        assert_eq!(app.voice_settings.output_gain(), 0.);
    }

    #[test]
    fn automatic_audio_disconnect_return_preserves_user_mute_and_volume() {
        for silent in [false, true] {
            let mut app = BitWave::default();
            app.ports.auto_headphones = true;
            app.voice_settings.set_silent(silent);
            app.voice_settings.volume.store(42, Ordering::Relaxed);
            app.apply_devices(devices(None));
            let saved = app.ports.clone();
            app.apply_devices(devices(Some(Link::radio(51))));
            assert_eq!(app.playback_port().id(), Some("headset"));
            assert_eq!(
                app.auto_audio.input(&app.ports.mic).id(),
                Some("headset-mic")
            );
            assert!(app.keys.blocked && !app.active_mic());
            for absent in [Some(Link::disconnected()), None] {
                app.keys.blocked = false;
                app.apply_devices(devices(absent));
                assert!(app.keys.blocked && app.voice_settings.waiting_for_output());
                assert_eq!(app.voice_settings.output_gain(), 0.);
                assert!(app.listening().silent());
                app.apply_devices(devices(Some(Link::radio(255))));
                assert!(app.voice_settings.waiting_for_output());
                app.apply_devices(devices(Some(Link::radio(0))));
                assert!(!app.voice_settings.waiting_for_output());
                assert_eq!(
                    app.voice_settings.output_gain(),
                    if silent { 0. } else { 0.42 }
                );
                assert_eq!(app.voice_settings.silent(), silent);
                assert!(app.keys.blocked && !app.active_mic());
                assert_eq!(app.ports, saved);
            }
        }
    }

    #[test]
    fn automatic_audio_same_names_and_delayed_microphone() {
        let mut app = BitWave::default();
        app.ports.auto_headphones = true;
        let mut partial = devices(Some(Link::radio(51)));
        partial.mic.ports.pop();
        app.apply_devices(partial);
        assert!(app.auto_audio.mic.is_none());
        let mut ambiguous = devices(Some(Link::radio(51)));
        ambiguous.groups.insert("unrelated".into(), [2; 16]);
        assert!(ambiguous.paired_input("headset").is_none());
        app.apply_devices(devices(Some(Link::radio(51))));
        assert_eq!(
            app.auto_audio.mic.as_ref().and_then(Port::id),
            Some("headset-mic")
        );
        assert!(app.keys.blocked);
    }

    #[test]
    fn automatic_audio_replacement_requires_a_new_headset() {
        let mut app = BitWave::default();
        app.ports.auto_headphones = true;
        app.apply_devices(devices(Some(Link::radio(50))));
        app.apply_devices(devices(None));
        assert!(app.voice_settings.waiting_for_output());
        let mut replacement = devices(None);
        replacement.speakers.ports.push(port("second"));
        replacement
            .speakers
            .kinds
            .insert("second".into(), OutputKind::Headphones);
        replacement.groups.insert("second".into(), [1; 16]);
        app.apply_devices(replacement);
        assert_eq!(app.playback_port().id(), Some("second"));
        assert_eq!(
            app.auto_audio.mic.as_ref().and_then(Port::id),
            Some("unrelated")
        );
        assert!(!app.voice_settings.waiting_for_output() && app.keys.blocked);
    }

    #[test]
    fn automatic_audio_manual_choice_survives_timeouts_and_old_samples() {
        let mut app = BitWave::default();
        app.ports.auto_headphones = true;
        app.apply_devices(devices(Some(Link::radio(50))));
        app.set_speaker(1).unwrap();
        app.keys.blocked = false;
        for level in [51, 255, 52] {
            app.apply_devices(devices(Some(Link::radio(level))));
            assert_eq!(app.playback_port().id(), Some("desk"));
            assert!(!app.keys.blocked);
        }
        app.apply_devices(devices(Some(Link::disconnected())));
        app.apply_devices(devices(Some(Link::radio(49))));
        assert_eq!(app.playback_port().id(), Some("headset"));
        assert!(app.keys.blocked);
    }

    #[test]
    fn automatic_audio_wired_headphones_follow_endpoint_not_default_speakers() {
        let mut app = BitWave::default();
        app.ports.auto_headphones = true;
        let mut plugged = devices(Some(Link::radio(255)));
        plugged.receivers.clear();
        app.apply_devices(plugged);
        assert_eq!(app.playback_port().id(), Some("headset"));
        app.apply_devices(devices(None));
        assert!(app.voice_settings.waiting_for_output());
        app.set_speaker(1).unwrap();
        assert_eq!(app.playback_port().id(), Some("desk"));
        assert!(!app.voice_settings.waiting_for_output());
    }

    #[test]
    #[ignore = "Opens a silent local headset stream and simulates loss with automatic switching disabled"]
    fn windows_headphone_disconnect_manual() -> anyhow::Result<()> {
        let mut app = BitWave::default();
        let sample = Snapshot::scan(&[None, None], [Link::default(); 2]).unwrap();
        let port = sample
            .speakers
            .ports
            .iter()
            .find(|p| {
                p.id().is_some_and(|id| {
                    sample.headphone(id, &app.ports)
                        && sample
                            .receivers
                            .get(id)
                            .is_none_or(|link| link.battery().is_some())
                })
            })
            .expect("connect headphones");
        let id = port.id().unwrap();
        app.voice_settings.volume.store(0, Ordering::Relaxed);
        app.call = Some(Call::listen(
            Default::default(),
            app.voice_settings.clone(),
            port,
        )?);
        assert!(app.can_recover_audio() && !app.ports.auto_headphones);
        let saved = app.ports.clone();
        app.apply_devices(Snapshot::default());
        assert!(app.voice_settings.waiting_for_output() && app.call.is_some());
        let pair = connection::inspect(&[None, Some(id.to_owned())]);
        app.apply_devices(Snapshot::selected(id, pair[1]).unwrap());
        let call = app.call.as_ref().unwrap();
        assert!(!app.voice_settings.waiting_for_output() && !call.mic());
        assert!(call.error().is_none() && app.keys.blocked);
        assert_eq!(call.output().id.as_deref(), Some(id));
        let playback = crate::app_sound::Track::default().play(
            crate::audio::Mixer::default().app_tap(),
            app.playback_port(),
            app.voice_settings.clone(),
        )?;
        assert_eq!(playback.output.id.as_deref(), Some(id));
        assert_eq!(app.ports, saved);
        println!("Restored manual output: {}", port.label());
        Ok(())
    }

    #[test]
    #[ignore = "Opens a silent local Windows output and simulates device loss, no capture or network"]
    fn windows_silent_output_recovery() -> anyhow::Result<()> {
        let mut app = BitWave::default();
        app.ports.auto_headphones = true;
        app.voice_settings.volume.store(0, Ordering::Relaxed);
        let scan = || Snapshot::scan(&[None, None], [Link::default(); 2]).unwrap();
        app.apply_devices(scan());
        let id = app
            .playback_port()
            .id()
            .expect("connect headphones")
            .to_owned();
        app.call = Some(Call::listen(
            Default::default(),
            app.voice_settings.clone(),
            app.playback_port(),
        )?);
        let elapsed = app.call.as_ref().unwrap().elapsed();
        app.apply_devices(Snapshot::default());
        assert!(app.voice_settings.waiting_for_output() && app.call.is_some());
        app.apply_devices(scan());
        let call = app.call.as_ref().unwrap();
        assert!(!app.voice_settings.waiting_for_output() && !call.mic());
        assert!(call.elapsed() >= elapsed && call.error().is_none());
        assert_eq!(call.output().id.as_ref(), Some(&id));
        println!("Restored silent output: {}", app.playback_port().label());
        Ok(())
    }

    #[test]
    #[ignore = "Reads local Windows endpoint identities and receiver status without opening streams"]
    fn windows_automatic_audio() {
        let sample = Snapshot::scan(&[None, None], [Link::default(); 2]).unwrap();
        for port in &sample.speakers.ports {
            let Some(id) = port.id() else { continue };
            let paired = sample.paired_input(id).map(Port::label);
            println!(
                "{} -> {:?}, battery {:?}",
                port.label(),
                paired,
                sample.receivers.get(id).and_then(|l| l.battery())
            );
        }
        let mut app = BitWave::default();
        app.ports.auto_headphones = true;
        app.apply_devices(sample);
        println!(
            "Chosen: {} / {}",
            app.playback_port().label(),
            app.auto_audio.input(&app.ports.mic).label()
        );
        assert!(!app.active_mic() && app.call.is_none() && app.playback.is_none());
    }
}
