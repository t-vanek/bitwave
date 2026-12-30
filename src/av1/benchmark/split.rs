//! Measure each endpoint independently. No network, capture or duplicated frames.
use super::*;

// Keep a bounded, contiguous sequence from the sender (including the first
// keyframe). Feed it in order into a fresh receiver only after dropping the
// encoder. Measure throughput without a 60 Hz input cap to expose headroom.
const WARM: usize = 60;
const COUNT: usize = 360;

struct Pace {
    start: Instant,
    next: u64,
    missed: u64,
    enabled: bool,
}

impl Pace {
    fn new(enabled: bool) -> Self {
        Self {
            start: Instant::now(),
            next: 0,
            missed: 0,
            enabled,
        }
    }

    fn slot(&self) -> u64 {
        (self.start.elapsed().as_nanos() * FPS as u128 / 1_000_000_000) as u64
    }

    fn ready(&self) -> bool {
        !self.enabled || self.slot() >= self.next
    }

    fn accepted(&mut self, slot: u64) {
        if self.enabled {
            self.missed += slot.saturating_sub(self.next);
            self.next = slot + 1;
        }
    }

    fn wait(&self) {
        let retry = Duration::from_millis(2);
        let delay = Duration::from_nanos((self.next * 1_000_000_000).div_ceil(FPS as u64))
            .saturating_sub(self.start.elapsed());
        thread::park_timeout(if delay.is_zero() { retry } else { delay });
    }
}

#[derive(Default)]
struct Measurements {
    last: Option<Instant>,
    gaps: Vec<Duration>,
    completed: usize,
}

impl Measurements {
    fn complete(&mut self) {
        let now = Instant::now();
        if self.completed >= WARM {
            self.gaps.push(now.duration_since(self.last.unwrap()));
        }
        self.last = Some(now);
        self.completed += 1;
    }

    fn print(mut self, stage: &str, count: usize, pace: &Pace) {
        assert_eq!(self.gaps.len(), count);
        let elapsed: Duration = self.gaps.iter().sum();
        self.gaps.sort_unstable();
        println!(
            "{stage} · {:.2} FPS · P95 {:.2} ms · maximum {:.2} ms",
            count as f64 / elapsed.as_secs_f64(),
            self.gaps[count * 95 / 100 - 1].as_secs_f64() * 1000.,
            self.gaps.last().unwrap().as_secs_f64() * 1000.
        );
        if pace.enabled {
            println!(
                "Mezery nad 25 ms {} · přeskočené termíny včetně zahřátí {}",
                self.gaps
                    .iter()
                    .filter(|&&d| d > Duration::from_millis(25))
                    .count(),
                pace.missed
            );
        }
    }
}

fn endpoints(codec: VideoCodec, color: Color, paced: bool) -> Result<()> {
    let count = if paced { 900 } else { COUNT };
    let _device = super::super::Codec::decoder().context("Chybí D3D12")?;
    let q = Quality {
        codec,
        ..Scenario::Minute.quality(color, 0)
    };
    let mut packets = VecDeque::new();
    let mut bytes = 0;
    let metrics = Metrics::default();
    let _timer = crate::video::VideoTimer::start();
    println!("{} · {} · 3840 × 2160", codec.label(), color.label());
    {
        let mut filter = source(q)?;
        let mut encoder = Compressor::new(q)?;
        let mut sent = 0;
        let mut stats = Measurements::default();
        let mut pace = Pace::new(paced);
        while packets.len() < count + WARM {
            ensure!(
                pace.start.elapsed() < Duration::from_secs(90),
                "Kodér se zastavil"
            );
            while let Some((packet, _)) = encoder.poll(&metrics)? {
                stats.complete();
                bytes += packet.len();
                ensure!(!packet.is_empty() && bytes <= 128 * 1024 * 1024);
                packets.push_back(packet);
            }
            let slot = pace.slot();
            if sent < count + WARM
                && (!paced || slot >= pace.next)
                && !encoder.full()
                && let Some(raw) = pattern(&mut filter, 4 + sent as u32)?
                && encoder.submit(raw, false, "split")?
            {
                pace.accepted(slot);
                sent += 1;
                continue;
            }
            if packets.len() < count + WARM {
                encoder.arm()?;
                pace.wait();
            }
        }
        ensure!(metrics.snapshot().skipped == 0);
        stats.print("Převod a kódování", count, &pace);
    }
    let mut player = Player::default();
    let mut stats = Measurements::default();
    let mut pace = Pace::new(paced);
    while stats.completed < count + WARM {
        ensure!(
            pace.start.elapsed() < Duration::from_secs(90),
            "Dekodér se zastavil"
        );
        while let Some((_, image)) = player.poll(&metrics)? {
            ensure!(image.codec == codec && image.size == [3840, 2160] && image.color == color);
            stats.complete();
        }
        if pace.ready()
            && let Some(packet) = packets.front()
        {
            let slot = pace.slot();
            match player.submit(1, packet)? {
                Admission::Submitted => {
                    pace.accepted(slot);
                    packets.pop_front();
                    continue;
                }
                Admission::Busy => (),
                Admission::Lost => anyhow::bail!("Ztracena návaznost"),
            }
        }
        if stats.completed < count + WARM {
            player.arm()?;
            pace.wait();
        }
    }
    stats.print("Dekódování a převod", count, &pace);
    Ok(())
}

#[test]
#[ignore = "Local 4K encoder and decoder throughput measured separately"]
fn hardware_split_endpoints() -> Result<()> {
    for kind in [VideoCodec::H264, VideoCodec::Hevc, VideoCodec::Av1] {
        for &color in modes(kind) {
            endpoints(kind, color, false)?;
        }
    }
    Ok(())
}

#[test]
#[ignore = "Local paced 4K60 encoder and decoder measured separately"]
fn hardware_paced_endpoints() -> Result<()> {
    for kind in [VideoCodec::H264, VideoCodec::Hevc, VideoCodec::Av1] {
        for &color in modes(kind) {
            endpoints(kind, color, true)?;
        }
    }
    Ok(())
}
