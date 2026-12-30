use super::*;

#[test]
fn settings_round_trip() {
    let c = Controls::default();
    for noise in [
        Noise::Off,
        Noise::Mild,
        Noise::Normal,
        Noise::Strong,
        Noise::Neural,
    ] {
        for echo in [false, true] {
            for peaks in [false, true] {
                let settings = Settings { noise, echo, peaks };
                c.set(settings);
                assert!(c.get() == settings);
            }
        }
    }
}
fn noise_source() -> impl FnMut() -> f32 {
    let mut x = 1u32;
    move || {
        x = x.wrapping_mul(1664525).wrapping_add(1013904223);
        x as i32 as f32 / 2147483648.
    }
}
fn energy(p: &[f32]) -> f64 {
    p.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>()
}
fn suppression(input: f64, output: f64) -> f64 {
    10. * (input / output.max(1e-12)).log10()
}

#[test]
fn echo_and_room_reflection() -> Result<()> {
    let mut p = Processor::new()?;
    let mut rnd = noise_source();
    let mut playback = vec![0.; RATE as usize * 6];
    let mut a = 0.;
    let mut b = 0.;
    let mut wave = 0.;
    let reference = Reference::default();
    for frame in 0..300 {
        let mut mic = [0.; PACKET];
        let mut render = [0.; PACKET];
        for i in 0..PACKET {
            let j = frame * PACKET + i;
            wave = wave * 0.83 + rnd() * 0.22;
            playback[j] = wave;
            render[i] = wave;
            if j >= 1240 {
                mic[i] = 0.47 * playback[j - 651] + 0.18 * playback[j - 1240];
            }
        }
        reference.voices.push(&render.map(|x| x * 0.7));
        reference.app.push(&render.map(|x| x * 0.3));
        let out = p.process(
            mic,
            &reference.read(),
            Settings {
                noise: Noise::Off,
                echo: true,
                peaks: false,
            },
        );
        if frame >= 180 {
            a += energy(&mic);
            b += energy(&out.map(|x| x as f32 / 32768.));
        }
    }
    let db = suppression(a, b);
    println!("Simulated echo after convergence: {db:.1} dB reduction");
    assert!(db > 12.);
    Ok(())
}

#[test]
fn fan_and_local_speech() -> Result<()> {
    let mut p = Processor::new()?;
    let mut rnd = noise_source();
    let (mut a, mut b, mut speech) = (0., 0., 0.);
    for frame in 0..300 {
        let mic = std::array::from_fn(|i| {
            let t = (frame * PACKET + i) as f32 / RATE as f32;
            let fan = rnd() * 0.016 + (t * std::f32::consts::TAU * 110.).sin() * 0.025;
            if frame < 230 {
                return fan;
            }
            let pitch = std::f32::consts::TAU * (t * 170. + 4. * (t * 7.).sin());
            fan + (0.19 * pitch.sin() + 0.1 * (2. * pitch).sin() + 0.04 * (pitch * 4.).sin())
                * (t * 12.).cos().abs()
        });
        let out = p.process(mic, &[0; PACKET], Settings::default());
        let e = energy(&out.map(|x| x as f32 / 32768.));
        if (150..225).contains(&frame) {
            a += energy(&mic);
            b += e;
        }
        if frame > 235 {
            speech += e;
        }
    }
    let db = suppression(a, b);
    println!("Stationary fan after convergence: {db:.1} dB reduction; voice energy {speech:.2}");
    assert!(db > 5. && speech > 25.);
    Ok(())
}

#[test]
fn clicks_limiting_and_dry_bypass() -> Result<()> {
    let mut p = Processor::new()?;
    let mut mic = [0.1; PACKET];
    mic[27] = 1.;
    mic[125..139].fill(-1.);
    let opts = Settings {
        noise: Noise::Off,
        echo: false,
        peaks: true,
    };
    let out = p.process(mic, &[0; PACKET], opts);
    assert_eq!(out[27], out[26]);
    assert!(out.iter().all(|v| v.unsigned_abs() <= 27850));
    assert!(out[125] < -27500);
    let dry = p.process(
        mic,
        &[0; PACKET],
        Settings {
            peaks: false,
            ..opts
        },
    );
    assert_eq!(dry[27], 32767);
    assert_eq!(dry[5], 3276);
    Ok(())
}

fn convert(from: u32, to: u32, hz: f32) -> Result<Vec<f32>> {
    let mut converter = Converter::new(from, to)?;
    let input: Vec<_> = (0..from)
        .map(|i| (i as f32 * std::f32::consts::TAU * hz / from as f32).sin() * 0.5)
        .collect();
    let mut out = vec![];
    for piece in input.chunks(257) {
        let mut cursor = 0;
        while cursor < piece.len() {
            let mut chunk = [0.; 137];
            let (n, m) = converter.process(&piece[cursor..], &mut chunk);
            assert!(n + m > 0);
            out.extend(&chunk[..m]);
            cursor += n;
        }
    }
    Ok(out)
}

#[test]
fn rate_conversion_and_alias_rejection() -> Result<()> {
    for sr in [44100, 48000, 96000] {
        let voice = convert(sr, RATE, 700.)?;
        let high = convert(sr, RATE, 12000.)?;
        let play = convert(RATE, sr, 700.)?;
        assert!(voice.len().abs_diff(48000) <= 1 && play.len().abs_diff(sr as usize) <= 1);
        assert!(suppression(energy(&voice[512..]), energy(&high[512..])).abs() < 1.);
        if sr == 96000 {
            let ultrasonic = convert(sr, RATE, 32_000.)?;
            assert!(suppression(energy(&voice[512..]), energy(&ultrasonic[512..])) > 45.);
        }
        assert!((energy(&play[1000..]) / (play.len() - 1000) as f64 - 0.125).abs() < 0.01);
    }
    Ok(())
}
#[test]
fn contention_does_not_silence_prefetched_voice() {
    let mixer = Mixer::default();
    let mut local = Channels::new();
    let mut pending = Pending::new();
    let mut frame = [[0.; PACKET]; 2];
    let controls = Controls::default();
    for n in 0..3 {
        mixer.push(33, Some(n), &[0, 64].repeat(PACKET));
    }
    mixer.render(&mut local, &mut pending, &mut frame, &controls, true);
    let lock = mixer.sources.lock().unwrap();
    frame.fill([0.; PACKET]);
    mixer.render(&mut local, &mut pending, &mut frame, &controls, true);
    assert_eq!(frame, [[0.5; PACKET]; 2]);
    drop(lock);
}
#[test]
fn filtered_voice_over_local_call() -> Result<()> {
    use crate::{
        net::{Output, Session},
        room::{Action, Event},
    };
    use std::time::{Duration, Instant};
    let host = Session::start("Alice".into(), None);
    let Output::Invite(code) = host.rx.recv_timeout(Duration::from_secs(8))? else {
        panic!()
    };
    let guest = Session::start("Bob".into(), Some(code));
    for s in [&host, &guest] {
        crate::network_tests::full(s, 2);
        s.tx.try_send(Input::Do(Action::Call {
            listening: true,
            mic: true,
        }))
        .unwrap();
    }
    let controls = Controls::default();
    for (s, receiving) in [(&host, false), (&guest, true)] {
        loop {
            if let Output::Report(Event::State(r)) = s.rx.recv_timeout(Duration::from_secs(8))?
                && r.members.values().filter(|m| m.mic).count() == 2
            {
                // Pick the sender by the profile the receiver actually saw
                // in the handshake. Exercise the mesh-to-playout binding.
                if receiving {
                    let profile = r
                        .members
                        .values()
                        .find(|m| m.name == "Alice")
                        .unwrap()
                        .profile
                        .unwrap();
                    let mut mix = controls.mix.lock().unwrap();
                    mix.spatial = true;
                    mix.set(
                        &profile,
                        Placement {
                            pan: -70,
                            ..Default::default()
                        },
                    );
                }
                break;
            }
        }
    }
    let mut decoder = Channels::new();
    let mut power = [0.; 2];
    let mut pending = Pending::new();
    let mut out = [[0.; PACKET]; 2];
    let mut p = Processor::new()?;
    let mut played = 0;
    let start = Instant::now();
    for frame in 0..65 {
        if frame < 60 {
            let signal = std::array::from_fn(|i| {
                let t = (frame * PACKET + i) as f32 / RATE as f32;
                (std::f32::consts::TAU * (180. * t + 3. * (t * 11.).sin())).sin() * 0.22
            });
            let packet = p.process(signal, &[0; PACKET], Settings::default());
            host.tx
                .try_send(Input::Voice(
                    packet.into_iter().flat_map(i16::to_le_bytes).collect(),
                ))
                .unwrap();
        }
        let deadline = start + Duration::from_millis((frame as u64 + 1) * 20);
        std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
        guest
            .mixer
            .render(&mut decoder, &mut pending, &mut out, &controls, true);
        power[0] += energy(&out[0]);
        power[1] += energy(&out[1]);
        if energy(&out[0]) > 0.05 {
            played += 1;
        }
    }
    println!("Local call: {played} audible blocks, 60 generated");
    assert!(played >= 48 && decoder.len() == 1);
    let stats = guest.mixer.diagnostics();
    assert_eq!(stats.len(), 1);
    assert!(stats[0].1.is_some_and(|s| s.played >= 48 && s.kbps > 0.));
    assert!(
        power[0] > 3. * power[1] && power[1] > 0.,
        "Missing stereo placement: {power:?}"
    );
    Ok(())
}

// Keep the samples below the limiter and prefill the actual jitter buffer.
fn queue_voice(mixer: &Mixer, who: Id, sample: i16) {
    let pcm = sample.to_le_bytes().repeat(PACKET);
    for seq in 0..3 {
        mixer.push(who, Some(seq), &pcm);
    }
}

fn render_voice(mixer: &Mixer, local: &mut Channels, controls: &Controls, stereo: bool) -> Stereo {
    let mut out = [[0.; PACKET]; 2];
    Feed::Room(mixer.clone()).fill_block(local, &mut Pending::new(), &mut out, controls, stereo);
    out
}

#[test]
fn saved_fader_follows_the_profile_across_reconnect_and_restart() -> Result<()> {
    let alice = [11; 32];
    let mut settings = MixSettings::default();
    settings.set(
        &alice,
        Placement {
            volume: 50,
            ..Default::default()
        },
    );
    let saved = serde_json::to_vec(&settings)?;
    let controls = Controls::default();
    *controls.mix.lock().unwrap() = serde_json::from_slice(&saved)?;
    let mixer = Mixer::default();
    let mut local = Channels::new();
    for id in [17, 91] {
        mixer.bind(id, &alice);
        queue_voice(&mixer, id, 8192);
        assert_eq!(
            render_voice(&mixer, &mut local, &controls, true),
            [[0.125; PACKET]; 2]
        );
        mixer.forget_peer(id);
    }
    Ok(())
}

#[test]
fn rebound_transport_drops_the_old_profile_and_buffered_voice() {
    let controls = Controls::default();
    let mixer = Mixer::default();
    let mut local = Channels::new();
    let alice = [1; 32];
    let bob = [2; 32];
    controls.mix.lock().unwrap().automatic = false;
    controls.mix.lock().unwrap().set(
        &alice,
        Placement {
            volume: 0,
            ..Default::default()
        },
    );
    mixer.bind(7, &alice);
    queue_voice(&mixer, 7, 8192);
    assert_eq!(
        render_voice(&mixer, &mut local, &controls, true),
        [[0.; PACKET]; 2]
    );
    // Two packets remain in local playout and one in the network inbox.
    mixer.push(7, Some(3), &8192i16.to_le_bytes().repeat(PACKET));
    mixer.bind(7, &bob);
    queue_voice(&mixer, 7, -8192);
    mixer.push(7, Some(3), &(-8192i16).to_le_bytes().repeat(PACKET));
    for _ in 0..4 {
        assert_eq!(
            render_voice(&mixer, &mut local, &controls, true),
            [[-0.25; PACKET]; 2]
        );
    }
}

#[test]
fn temporary_fader_affects_only_its_room() {
    let alice = [23; 32];
    let controls = Controls::default();
    let saved = Placement {
        volume: 50,
        ..Default::default()
    };
    let temporary = Placement {
        volume: 150,
        ..Default::default()
    };
    controls.mix.lock().unwrap().set(&alice, saved);
    let visit = Mixer::default();
    let home = Mixer::default();
    visit.set_temporary(&alice, temporary);
    for (mixer, expected) in [(&visit, 0.375), (&home, 0.125)] {
        mixer.bind(3, &alice);
        queue_voice(mixer, 3, 8192);
        assert_eq!(
            render_voice(mixer, &mut Channels::new(), &controls, true),
            [[expected; PACKET]; 2]
        );
    }
    assert_eq!(visit.temporary(&alice), Some(temporary));
    assert_eq!(home.temporary(&alice), None);
    assert_eq!(controls.mix.lock().unwrap().get(&alice), saved);
}

#[test]
fn room_render_pans_stereo_and_preserves_mono_at_the_same_distance() {
    let controls = Controls::default();
    let mixer = Mixer::default();
    let alice = [19; 32];
    mixer.bind(5, &alice);
    for pan in [-100, 100] {
        {
            let mut settings = controls.mix.lock().unwrap();
            settings.spatial = true;
            settings.set(
                &alice,
                Placement {
                    volume: 100,
                    pan,
                    distance: 100,
                    ..Default::default()
                },
            );
        }
        queue_voice(&mixer, 5, 8192);
        let [left, right] = render_voice(&mixer, &mut Channels::new(), &controls, true);
        let (near, far) = if pan < 0 {
            (left, right)
        } else {
            (right, left)
        };
        assert!(energy(&near) > 10. * energy(&far));
        queue_voice(&mixer, 5, 8192);
        let mono = render_voice(&mixer, &mut Channels::new(), &controls, false);
        assert_eq!(mono[0], mono[1]);
        assert!((mono[0][0] - 0.1).abs() < 1e-6);
        assert!((energy(&left) + energy(&right) - 2. * energy(&mono[0])).abs() < 1e-4);
    }
}

#[test]
fn gain_mute_and_peak_protection() -> Result<()> {
    let controls = Controls::default();
    let mut p = Processor::new()?;
    let dry = Settings {
        echo: false,
        noise: Noise::Off,
        peaks: false,
    };
    for (pct, expected) in [(0, 0), (50, 4095), (100, 8191), (200, 16382)] {
        controls.microphone.store(pct, Ordering::Relaxed);
        let voice = p.with_gain([0.25; PACKET], &[0; PACKET], dry, controls.input_gain());
        assert_eq!(voice[100], expected);
    }
    let loud = p.with_gain(
        [0.9; PACKET],
        &[0; PACKET],
        Settings { peaks: true, ..dry },
        2.,
    );
    assert!(loud.iter().all(|v| v.unsigned_abs() <= 27850));
    for _ in 0..5 {
        p.with_gain([0.3; PACKET], &[0; PACKET], Settings::default(), 1.);
    }
    assert_eq!(
        p.with_gain([0.3; PACKET], &[0; PACKET], Settings::default(), 0.),
        [0; PACKET]
    );
    controls.volume.store(0, Ordering::Relaxed);
    assert_eq!(controls.output_gain(), 0.);
    controls.volume.store(45, Ordering::Relaxed);
    assert_eq!(controls.output_gain(), 0.45);
    Ok(())
}

#[test]
fn activity_requires_sound_and_expires() {
    let mixer = Mixer::default();
    mixer.push(5, None, &[0; VOICE_BYTES]);
    mixer.observe(6, &[0; 2]);
    assert_eq!(mixer.activity(5), 0.);
    assert_eq!(mixer.activity(6), 0.);
    mixer.push(5, None, &[28; VOICE_BYTES]);
    assert!(mixer.activity(5) > 0.);
    assert_eq!(mixer.activity(6), 0.);
    mixer.levels.lock().unwrap().get_mut(&5).unwrap().0 -= std::time::Duration::from_secs(1);
    assert_eq!(mixer.activity(5), 0.);
}

#[test]
fn push_to_talk_drops_blocks_immediately_on_release() {
    let (tx, mut rx) = tokio::sync::mpsc::channel(4);
    let mut voice = Destination::Room(tx.clone(), Some(0x78));
    assert!(voice.deliver_if_held([55; PACKET], |vk| vk == 0x78));
    assert!(matches!(rx.try_recv(), Ok(Input::Voice(_))));
    assert!(!voice.deliver_if_held([99; PACKET], |_| false));
    assert!(rx.try_recv().is_err());
    let mut continuous = Destination::Room(tx, None);
    assert!(continuous.deliver_if_held([5; PACKET], |_| panic!(
        "continuous voice must not poll keys"
    )));
    assert!(matches!(rx.try_recv(), Ok(Input::Voice(_))));
}

#[test]
fn quick_mix_levels_follow_session_clones_and_do_not_touch_other_rooms() {
    let mix = Mixer::default();
    let other = Mixer::default();
    let output = mix.clone();
    mix.voices.set(35);
    mix.ambient.level.set(0);
    assert_eq!(output.voices.gain(), 0.35);
    assert_eq!(output.ambient.level.gain(), 0.);
    assert_eq!(other.voices.gain(), 1.);
    assert_eq!(other.ambient.level.gain(), 1.);
    mix.voices.set(255);
    assert_eq!(output.voices.gain(), 1.);
}

#[test]
fn drift_stays_on_output_and_echo_reference() {
    let mixer = Mixer::default();
    let controls = Controls::default();
    controls.volume.store(0, Ordering::Relaxed);
    let mut feed = Feed::Room(mixer.clone());
    let mut block = [0.; PACKET];
    let mut local = Channels::new();
    let mut pending = Pending::new();
    let mut render = |dst: &mut Block| {
        let mut stereo = [[0.; PACKET]; 2];
        feed.fill_block(&mut local, &mut pending, &mut stereo, &controls, true);
        assert_eq!(stereo[0], stereo[1]);
        *dst = stereo[0];
    };
    render(&mut block);
    assert_eq!(block, [0.; PACKET]);
    mixer.ambient.set(Soundscape::Drift, 28, false);
    for _ in 0..60 {
        render(&mut block);
    }
    assert!(block.iter().any(|v| v.abs() > 0.001));
    assert!(mixer.reference.read().iter().any(|x| *x != 0));
    assert!(mixer.levels.lock().unwrap().is_empty());
    assert!(mixer.sources.lock().unwrap().queued.is_empty());
    controls.set_silent(true);
    render(&mut block);
    assert_eq!(block, [0.; PACKET]);
    controls.set_silent(false);
    for _ in 0..60 {
        render(&mut block);
    }
    mixer.observe(17, &[64; VOICE_BYTES]);
    for _ in 0..7 {
        render(&mut block);
    }
    assert_eq!(block, [0.; PACKET]);
}

#[test]
fn room_switch_crossfades_on_the_existing_output() {
    let old = Arc::new(Ambient::default());
    old.set(Soundscape::Rainfall, 50, false);
    let next = Arc::new(Ambient::default());
    next.set(Soundscape::Brook, 30, false);
    let (tx, rx) = mpsc::sync_channel(1);
    let mut feed = Feed::Drift(old.clone(), rx);
    let controls = Controls::default();
    let mut reference = drift::Loop::default();
    let mut channels = Channels::new();
    let mut pending = Pending::new();
    for frame in 0..110 {
        if frame == 64 {
            assert!(tx.try_send(next.clone()).is_ok());
        }
        if frame == 90 {
            next.sharing(true);
        }
        let mut stereo = [[0.; PACKET]; 2];
        feed.fill_block(&mut channels, &mut pending, &mut stereo, &controls, true);
        assert_eq!(stereo[0], stereo[1]);
        let block = stereo[0];
        let mut expected = [0.; PACKET];
        reference.mix(&mut expected, if frame < 64 { &old } else { &next }, false);
        assert_eq!(block, expected);
        if frame >= 100 {
            assert_eq!(block, [0.; PACKET]);
        }
    }
}
