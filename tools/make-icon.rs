// Rebuild the Windows multi-size waveform icon with rustc tools/make-icon.rs.
fn main() {
    let sizes = [16u32, 24, 32, 48, 64, 128, 256];
    let mut dir = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut images = Vec::new();
    for n in sizes {
        let start = images.len();
        let mask = ((n + 31) / 32) * 4 * n;
        for value in [40, n, 2 * n, 0x00200001, 0, n * n * 4, 0, 0, 0, 0] {
            images.extend(value.to_le_bytes());
        }
        for y in (0..n).rev() {
            for x in 0..n {
                let mut rgba = [0u32; 4];
                for sy in 0..4 {
                    for sx in 0..4 {
                        let map =
                            |a: u32, b: u32| ((a * 4 + b) as f32 + 0.5) * 16. / n as f32 - 32.;
                        let (x, y) = (map(x, sx), map(y, sy));
                        if (x.abs() - 14.).max(0.).powi(2) + (y.abs() - 14.).max(0.).powi(2)
                            > 17.5 * 17.5
                        {
                            continue;
                        }
                        let bar = [10., 24., 40., 20., 12.].iter().enumerate().any(|(i, h)| {
                            let dx = x - 8. * (i as f32 - 2.);
                            dx * dx + (y.abs() - h * 0.5 + 2.6).max(0.).powi(2) < 2.6 * 2.6
                        });
                        let c = if bar { [38, 38, 8] } else { [199, 235, 102] };
                        for i in 0..3 {
                            rgba[i] += c[i];
                        }
                        rgba[3] += 1;
                    }
                }
                for v in &rgba[..3] {
                    images.push((v / rgba[3].max(1)) as u8);
                }
                images.push(((rgba[3] * 255 + 8) / 16) as u8);
            }
        }
        images.resize(images.len() + mask as usize, 0);
        dir.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        dir.extend(((images.len() - start) as u32).to_le_bytes());
        dir.extend(((6 + 16 * sizes.len() + start) as u32).to_le_bytes());
    }
    dir.extend(images);
    std::fs::write("src/BitWave.ico", dir).unwrap();
}
