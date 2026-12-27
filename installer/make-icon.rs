// From repository root: rustc --edition 2024 installer/make-icon.rs -o make-icon
// Run the resulting executable from the root to regenerate app.ico.
#[path = "../src/bin/clipboard_tray/icon.rs"]
mod icon;

fn main() -> std::io::Result<()> {
    let sizes: [usize; 11] = [16, 20, 24, 28, 32, 40, 48, 64, 96, 128, 256];
    let mut directory = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut images = Vec::new();
    for n in sizes {
        let stride = n.div_ceil(32) * 4;
        let length = 40 + n * n * 4 + stride * n;
        let offset = 6 + 16 * sizes.len() + images.len();
        directory.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        directory.extend((length as u32).to_le_bytes());
        directory.extend((offset as u32).to_le_bytes());
        for field in [40, n, n * 2, 0x00200001, 0, 4 * n * n, 0, 0, 0, 0] {
            images.extend((field as u32).to_le_bytes());
        }
        let mut mask = vec![0; stride * n];
        // Snap the source rectangles to pixels so narrow lines stay sharp.
        let sample = |i: usize| ((2 * i + 1) * 16 - 1) / n;
        for row in 0..n {
            for x in 0..n {
                let c = icon::pixel(
                    sample(x),
                    sample(n - 1 - row),
                    icon::SHELL_BODY,
                    0xffffff,
                );
                if c == 0 {
                    mask[row * stride + x / 8] |= 128 >> (x % 8);
                }
                images.extend(c.to_le_bytes());
            }
        }
        images.extend(mask);
    }
    directory.extend(images);
    std::fs::write("app.ico", directory)
}
