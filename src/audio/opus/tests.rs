use super::*;
use std::f32::consts::TAU;

fn signal(n: usize, stereo: bool) -> Vec<u8> {
    let mut pcm = Vec::new();
    for i in 0..PACKET {
        let t = (n * PACKET + i) as f32 / 48_000.;
        let p = TAU * (182. * t + 1.6 * (t * 19.).sin());
        let x = 0.36 * p.sin() + 0.12 * (p * 2.).sin() + 0.06 * (p * 4.).sin();
        pcm.extend_from_slice(&((x * 32768.) as i16).to_le_bytes());
        if stereo {
            pcm.extend_from_slice(&((10000. * (TAU * 1820. * t).sin()) as i16).to_le_bytes());
        }
    }
    pcm
}

#[test]
fn roundtrip_both_rates_and_stereo_separation() {
    for kind in [VOICE, SOUND] {
        let mut tx = Senders::default();
        let mut rx = Stream::new(kind).unwrap();
        let now = Instant::now();
        let mut bytes = 0;
        let mut pcm = vec![0.; if kind == VOICE { PACKET } else { 2 * PACKET }];
        let mut energy = 0.;
        let mut diff = 0.;
        for n in 0..101 {
            let frame = tx.encode(&signal(n, kind == SOUND), kind).unwrap();
            assert!(frame.len() <= MAX);
            bytes += frame.len() - 1;
            assert!(rx.push(n as u16, frame, now + Duration::from_millis(n as u64 * 20)));
            if n == 0 {
                assert!(!rx.render(&mut pcm, 0));
                continue;
            }
            assert!(rx.render(&mut pcm, 0));
            assert!(pcm.iter().all(|v| v.is_finite()));
            energy += pcm.iter().map(|x| x * x).sum::<f32>();
            if kind == SOUND {
                diff += pcm
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|p| (p[0] - p[1]).powi(2))
                    .sum::<f32>();
            }
        }
        let kbps = bytes as f32 * 8. / 2020.;
        println!(
            "{}: {kbps:.1} kb/s",
            if kind == VOICE { "voice" } else { "stereo" }
        );
        assert!(energy > 100.);
        if kind == VOICE {
            assert!((30.0..=96.).contains(&kbps));
        } else {
            assert!(diff > 100. && (100.0..=248.).contains(&kbps));
        }
        assert_eq!((rx.stats.fec, rx.stats.plc, rx.stats.dropped), (0, 0, 0));
    }
}

#[test]
fn real_loss_recovers_previous_frame_without_consuming_carrier() {
    let mut sender = Senders::default();
    let mut rx = Stream::new(VOICE).unwrap();
    let now = Instant::now();
    let mut pcm = [0.; PACKET];
    let mut gaps = 0;
    for n in 0..152 {
        let packet = sender.encode(&signal(n, false), VOICE).unwrap();
        if n > 15 && n % 10 == 0 {
            gaps += 1;
        } else {
            assert!(rx.push(n as u16, packet, now + Duration::from_millis(20 * n as u64)));
        }
        if n >= 1 {
            assert!(rx.render(&mut pcm, 0));
            assert_eq!(rx.next, Some(n as u16));
        }
    }
    println!("single losses: {} FEC, {} PLC", rx.stats.fec, rx.stats.plc);
    assert_eq!(rx.stats.fec + rx.stats.plc, gaps);
    assert!(rx.stats.fec > 0);
    assert_eq!(rx.stats.played, 151);
    assert!(rx.render(&mut pcm, 0));
    assert!(rx.render(&mut pcm, 0));
    assert!(rx.render(&mut pcm, 0));
    assert!(!rx.render(&mut pcm, 0));
    assert_eq!(rx.stats.restarts, 1);
    assert_eq!(rx.stats.fec + rx.stats.plc, gaps + 2);
    assert!(pcm.iter().all(|x| *x == 0.));
}

#[test]
fn reorder_duplicates_wrap_gaps_and_format_validation() {
    let now = Instant::now();
    let mut sender = Senders::default();
    let mut rx = Stream::new(VOICE).unwrap();
    let mut out = [0.; PACKET];
    let frames: Vec<_> = (0..4)
        .map(|n| sender.encode(&signal(n, false), VOICE).unwrap())
        .collect();
    for n in [1, 0, 3, 2] {
        assert!(rx.push((n as u16).wrapping_sub(1), frames[n].clone(), now));
    }
    assert!(!rx.push(0, frames[1].clone(), now));
    for _ in 0..4 {
        assert!(rx.render(&mut out, 0));
    }
    assert_eq!((rx.stats.fec, rx.stats.plc), (0, 0));
    assert!(!rx.push(2, frames[3].clone(), now));
    assert_eq!(rx.stats.late, 1);
    for bad in [
        vec![],
        vec![VOICE],
        vec![VOICE; MAX + 1],
        vec![VOICE, 0],
        vec![SOUND, 12],
    ] {
        assert!(!rx.push(3, bad, now));
    }
    for n in 4..70 {
        rx.push(n, frames[0].clone(), now);
    }
    assert!(rx.queue.len() <= LIMIT && rx.stats.dropped > 0);
    assert!(rx.push(0, frames[0].clone(), now + Duration::from_secs(2)));
    assert_eq!(rx.stats().buffered_ms, 20);
    assert!(!rx.render(&mut out, 0));
}

#[test]
fn live_jitter_grows_then_releases_buffer() {
    let now = Instant::now();
    let mut tx = Senders::default();
    let frame = tx.encode(&signal(0, false), VOICE).unwrap();
    let mut rx = Stream::new(VOICE).unwrap();
    let mut peak = 0;
    let mut buffered = 0;
    let mut out = [0.; PACKET];
    for n in 0..1150u16 {
        let uneven = n < 520 && n % 2 == 1;
        let ms = u64::from(n) * 20 + if uneven { 19 } else { 0 };
        assert!(rx.push(n, frame.clone(), now + Duration::from_millis(ms)));
        peak = peak.max(rx.stats().target_ms);
        buffered = buffered.max(rx.stats().buffered_ms);
        if n > 0 {
            assert!(rx.render_voice(&mut out));
        }
    }
    println!("peak {peak}, buffered {buffered}, final {:?}", rx.stats());
    assert!((80..=100).contains(&peak) && buffered >= 60);
    assert_eq!(rx.stats().target_ms, 40);
    assert!(rx.stats().buffered_ms <= 45);
    assert_eq!(rx.stats.plc, 0);
}

#[test]
fn old_peers_receive_bandlimited_pcm() {
    let mut sender = Senders::default();
    let mixer = crate::audio::Mixer::default();
    let legacy = sender.legacy(&signal(1, false)).unwrap();
    assert_eq!(legacy.len(), 640);
    mixer.push_legacy(7, Some(3), &legacy);
    assert!(mixer.first(7).unwrap() > 0.05);
    assert!(mixer.stats(7).is_none());
    mixer.push_opus(7, 4, sender.encode(&signal(2, false), VOICE).unwrap());
    assert!(mixer.stats(7).is_some());
    mixer.stop_speaker(7);
    assert!(mixer.first(7).is_none());
}
