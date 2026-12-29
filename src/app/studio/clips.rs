//! Only the importing peer reads the WAV container. Shared clips are raw
//! unsigned 8-bit 12 kHz mono. The player expands and attenuates them locally.
use anyhow::{Context, Result, ensure};
use std::io::Read;

pub(super) fn choose() -> Result<Option<Vec<u8>>> {
    let Some(path) = crate::files::choose_open() else {
        return Ok(None);
    };
    ensure!(path.is_file(), "Vyber soubor WAV.");
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 1024 * 1024, "WAV může mít nejvýše 1 MiB.");
    Ok(Some(decode(&bytes)?))
}
fn decode(wav: &[u8]) -> Result<Vec<u8>> {
    const FORMAT: &str = "Vyber WAV PCM 16 bitů, mono nebo stereo, 12 až 96 kHz.";
    let word = |a: &[u8]| u16::from_le_bytes([a[0], a[1]]);
    let int = |a: &[u8]| u32::from_le_bytes([a[0], a[1], a[2], a[3]]) as usize;
    ensure!(
        wav.len() >= 12
            && &wav[..4] == b"RIFF"
            && &wav[8..12] == b"WAVE"
            && int(&wav[4..]) == wav.len() - 8,
        FORMAT
    );
    let mut rest = &wav[12..];
    let (mut format, mut sound) = (None, None);
    while !rest.is_empty() {
        ensure!(rest.len() >= 8, FORMAT);
        let len = int(&rest[4..]);
        let chunk = rest.get(8..8 + len).context(FORMAT)?;
        match &rest[..4] {
            b"fmt " => {
                ensure!(
                    format.is_none() && len >= 16 && word(chunk) == 1 && word(&chunk[14..]) == 16,
                    FORMAT
                );
                let channels = word(&chunk[2..]) as usize;
                let rate = int(&chunk[4..]);
                ensure!(
                    (1..=2).contains(&channels)
                        && (12000..=96000).contains(&rate)
                        && word(&chunk[12..]) as usize == channels * 2,
                    FORMAT
                );
                format = Some((channels, rate));
            }
            b"data" => {
                ensure!(sound.is_none(), FORMAT);
                sound = Some(chunk);
            }
            _ => {}
        }
        rest = rest.get(8 + len + (len % 2)..).context(FORMAT)?;
    }
    let (channels, rate) = format.context(FORMAT)?;
    let data = sound.context(FORMAT)?;
    let frames = data.len() / (2 * channels);
    ensure!(
        data.len() == frames * 2 * channels && (rate / 40..=rate).contains(&frames),
        "Zvuk musí trvat 25 ms až 1 sekundu."
    );
    let mut out = Vec::with_capacity(12000);
    for i in 0..frames * 12000 / rate {
        let first = i * rate / 12000 * channels;
        let end = (i + 1) * rate / 12000 * channels;
        let sum: i32 = data[2 * first..2 * end]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&v| i16::from_le_bytes(v) as i32)
            .sum();
        out.push(((sum / (end - first) as i32 + 32768) >> 8) as u8);
    }
    Ok(out)
}

pub(in crate::app) fn playback(clip: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(clip.len() * 4);
    for (i, &sample) in clip.iter().enumerate() {
        let ramp = i.min(clip.len() - 1 - i).min(60) as i16;
        let v = (sample as i16 - 128) * ramp;
        out.extend_from_slice(&v.to_le_bytes());
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn studio_pcm_bounds_and_truncation() -> Result<()> {
        let mut wav = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x02\0".to_vec();
        for n in [48000_u32, 192000, 0x00100004] {
            wav.extend_from_slice(&n.to_le_bytes());
        }
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&192000u32.to_le_bytes());
        wav.resize(44 + 192000, 0x77);
        wav[4..8].copy_from_slice(&192036u32.to_le_bytes());
        let clip = decode(&wav)?;
        assert_eq!(clip.len(), 12000);
        let pcm = playback(&clip);
        assert_eq!(pcm.len(), 48000);
        assert_eq!(&pcm[..4], &[0; 4]);
        for n in 0..45 {
            assert!(decode(&wav[..n]).is_err());
        }
        wav[40..44].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(decode(&wav).is_err());
        Ok(())
    }
}
