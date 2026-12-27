// Canonical 32 × 32 shape used by both the live tray and the embedded ICO.
// Color values are 0xAARRGGBB (BGRA bytes in the little-endian Windows DIB).
pub const SHELL_BODY: u32 = 0;
pub fn pixel(x: usize, y: usize, body: u32, ink: u32) -> u32 {
    let frame = (4..28).contains(&x) && (4..31).contains(&y);
    let clip = (10..22).contains(&x) && (1..8).contains(&y);
    let line = (9..23).contains(&x) && matches!(y, 12..=14 | 18..=20 | 24..=25);
    if line || clip {
        0xff000000 | ink
    } else if frame {
        0xff000000 | body
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ICO: &[u8] = include_bytes!("../../../app.ico");
    fn word(at: usize) -> usize {
        u16::from_le_bytes(ICO[at..at + 2].try_into().unwrap()) as usize
    }
    fn dword(at: usize) -> usize {
        u32::from_le_bytes(ICO[at..at + 4].try_into().unwrap()) as usize
    }

    #[test]
    fn shell_icon_has_all_dpi_sizes_and_transparency_masks() {
        let sizes = [16, 20, 24, 28, 32, 40, 48, 64, 96, 128, 256];
        assert_eq!((word(0), word(2), word(4)), (0, 1, sizes.len()));
        let mut offset = 6 + sizes.len() * 16;
        for (i, n) in sizes.into_iter().enumerate() {
            let dir = 6 + i * 16;
            assert_eq!(&ICO[dir..dir + 4], &[n as u8, n as u8, 0, 0]);
            assert_eq!(
                (word(dir + 4), word(dir + 6), dword(dir + 12)),
                (1, 32, offset)
            );
            assert_eq!(
                (dword(offset), dword(offset + 4), dword(offset + 8)),
                (40, n, n * 2)
            );
            assert_eq!((word(offset + 12), word(offset + 14)), (1, 32));
            let stride = n.div_ceil(32) * 4;
            let len = 40 + 4 * n * n + n * stride;
            assert_eq!(dword(dir + 8), len);
            let bits = offset + 40;
            let mask = bits + 4 * n * n;
            for row in 0..n {
                for x in 0..n {
                    let c = dword(bits + 4 * (row * n + x));
                    let transparent = ICO[mask + stride * row + x / 8] & (128 >> (x % 8)) != 0;
                    assert_eq!(transparent, c == 0);
                    assert!(matches!(c, 0 | 0xff000000 | 0xffffffff));
                }
            }
            offset += len;
        }
        assert_eq!(offset, ICO.len());
    }

    #[test]
    fn shell_32_matches_monochrome_light_tray() {
        let p = super::super::palette(false, 0x0067c0, true);
        let start = dword(6 + 4 * 16 + 12) + 40;
        for y in 0..32 {
            for x in 0..32 {
                let drawn = pixel(x, y, p.icon, p.icon_ink);
                let actual = dword(start + 4 * ((31 - y) * 32 + x)) as u32;
                assert_eq!(actual, drawn);
                let expected = match (x, y) {
                    (10..=21, 1..=7) | (9..=22, 12..=14 | 18..=20 | 24..=25) => 0xffffffff,
                    (4..=27, 4..=30) => 0xff000000,
                    _ => 0,
                };
                assert_eq!(actual, expected);
            }
        }
    }
}
