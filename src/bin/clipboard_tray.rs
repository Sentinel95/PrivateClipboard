// Private Clipboard 0.9.9 | Windows 11 x64 | Rust 2024
// The EXE and adaptive tray share the same clipboard artwork.
// This program stays visible in the tray and keeps an encrypted local history.
// Win+V uses RegisterHotKey where possible, otherwise a shortcut filter while enabled.
// No typed text is logged. GitHub release checks are opt-in. Sign-in launch is opt-in.
#![cfg_attr(windows, windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code))]
#![allow(unsafe_op_in_unsafe_fn)]

use std::{fs, io, path::Path};

#[path = "clipboard_tray/icon.rs"]
mod icon;
#[path = "clipboard_tray/tray.rs"]
mod tray;
#[path = "clipboard_tray/updates.rs"]
mod updates;

const ROWS: usize = 4;
const WIDTH: i32 = 402;
const HEIGHT: i32 = 554;
const FIRST: i32 = 126;
#[path = "clipboard_tray/search.rs"]
mod search;
#[cfg(windows)]
use search::Search;
const STEP: i32 = 94;
const CARD: i32 = 88;
#[path = "clipboard_tray/archive.rs"]
mod archive;
#[path = "clipboard_tray/vault.rs"]
mod vault;
use archive::legacy_dimensions;
#[cfg(test)]
use archive::{load_history, store};
const NAME: &str = "Private Clipboard";
fn tray_tooltip() -> [u16; 128] {
    let mut tip = [0; 128];
    for (slot, c) in tip.iter_mut().take(127).zip(NAME.encode_utf16()) {
        *slot = c;
    }
    tip
}
const MAX_BYTES: usize = 2 * 1024 * 1024;
const SETTINGS: usize = 7;
const CLEAR_BUTTON: (i32, i32, i32, i32) = (262, 48, 120, 26);
const OPTION_TOP: i32 = 76;
const OPTION_STEP: i32 = 60;
const V_KEY: u32 = 0x56;

fn scale(n: i32, dpi: i32) -> i32 {
    (n * dpi + 48) / 96
}
fn write_json(
    path: &Path,
    write: impl FnOnce(&mut io::BufWriter<fs::File>) -> serde_json::Result<()>,
) -> io::Result<()> {
    use std::io::Write;
    let tmp = path.with_extension("tray.tmp");
    let write_result = (|| {
        let mut out = io::BufWriter::new(fs::File::create(&tmp)?);
        write(&mut out).map_err(io::Error::other)?;
        out.flush()?;
        drop(out);
        fs::rename(&tmp, path)
    })();
    if write_result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    write_result
}
// Persist opt-outs between launches, independent of the older history file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Preferences {
    updates: updates::Schedule,
    paused: bool,
    win_v: bool,
}
impl Preferences {
    fn load(dir: &Path) -> Result<Self, String> {
        let data = match fs::read(dir.join("preferences.json")) {
            Ok(data) => data,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(Self {
                    paused: false,
                    win_v: true,
                    updates: Default::default(),
                });
            }
            Err(e) => return Err(e.to_string()),
        };
        let error = "Unable to read preferences.json. Fix or rename that file before launching.";
        let v: serde_json::Value = serde_json::from_slice(&data).map_err(|_| error)?;
        Ok(Self {
            updates: updates::Schedule::from_json(&v["updates"]),
            paused: v["paused"].as_bool().ok_or(error)?,
            win_v: v["win_v"].as_bool().ok_or(error)?,
        })
    }
    fn save(&self, dir: &Path) -> io::Result<()> {
        let json = serde_json::json!({"paused":self.paused,"win_v":self.win_v,"updates":self.updates.json()});
        write_json(&dir.join("preferences.json"), |out| {
            serde_json::to_writer_pretty(out, &json)
        })
    }
}
fn is_physical_v(key: u32, flags: u32) -> bool {
    key == V_KEY && flags & 0x12 == 0
}
fn preview(text: &str) -> String {
    let mut p = String::new();
    let mut space = false;
    for c in text.chars().take(300) {
        if c.is_whitespace() || c.is_control() {
            space = true;
            continue;
        }
        if space && !p.is_empty() {
            p.push(' ');
        }
        space = false;
        p.push(c);
    }
    if p.is_empty() {
        p.push_str("(Whitespace)");
    }
    p
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeyAction {
    Pass,
    Toggle,
    Consume,
}
#[derive(Default)]
struct WinV {
    swallowed: bool,
}
impl WinV {
    fn handle(&mut self, key: u32, up: bool, win: bool, other_modifier: bool) -> KeyAction {
        if key != V_KEY {
            return KeyAction::Pass;
        }
        if self.swallowed {
            if up {
                self.swallowed = false
            }
            return KeyAction::Consume;
        }
        if !up && win && !other_modifier {
            self.swallowed = true;
            KeyAction::Toggle
        } else {
            KeyAction::Pass
        }
    }
}
fn row_at(x: i32, y: i32) -> Option<usize> {
    if !(14..WIDTH - 14).contains(&x) || y < FIRST {
        return None;
    }
    let row = ((y - FIRST) / STEP) as usize;
    (row < ROWS && (y - FIRST) % STEP < CARD).then_some(row)
}
fn option_at(x: i32, y: i32) -> Option<usize> {
    if !(14..WIDTH - 14).contains(&x) || y < OPTION_TOP {
        return None;
    }
    let row = ((y - OPTION_TOP) / OPTION_STEP) as usize;
    (row < SETTINGS && (y - OPTION_TOP) % OPTION_STEP < 56).then_some(row)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Close,
    ClearSearch,
    ClearHistory(u64),
    More,
    Resume,
    Current(u32),
    Entry(usize, u64),
    Option(usize),
}
fn target(
    x: i32,
    y: i32,
    settings: bool,
    first: usize,
    len: usize,
    revision: u64,
) -> Option<Target> {
    if (8..46).contains(&y) {
        if (WIDTH - 49..WIDTH - 5).contains(&x) {
            return Some(Target::Close);
        }
        if (WIDTH - 100..WIDTH - 49).contains(&x) {
            return Some(Target::More);
        }
    }
    if settings {
        return option_at(x, y).map(Target::Option);
    }
    let (left, top, w, h) = CLEAR_BUTTON;
    if (left..left + w).contains(&x) && (top..top + h).contains(&y) {
        return Some(Target::ClearHistory(revision));
    }
    let i = first + row_at(x, y)?;
    (i < len).then_some(Target::Entry(i, revision))
}
fn selected_range(index: usize, first: usize, len: usize) -> (usize, usize) {
    let selected = index.min(len.saturating_sub(1));
    let first = first
        .min(len.saturating_sub(ROWS))
        .min(selected)
        .max((selected + 1).saturating_sub(ROWS));
    (selected, first)
}
fn navigate_index(key: usize, current: usize, len: usize) -> usize {
    let n = match key {
        38 => current.saturating_sub(1),
        40 => current + 1,
        33 => current.saturating_sub(ROWS),
        34 => current + ROWS,
        36 => 0,
        35 => len,
        _ => current,
    };
    n.min(len.saturating_sub(1))
}
fn rgb(hex: u32) -> u32 {
    hex.swap_bytes() >> 8
}
fn mix(a: u32, b: u32, percent: u32) -> u32 {
    let channel = |shift: u32| {
        ((((a >> shift) & 255) * (100 - percent) + ((b >> shift) & 255) * percent + 50) / 100)
            << shift
    };
    channel(16) | channel(8) | channel(0)
}
fn luminance(c: u32) -> f64 {
    let linear = |shift: u32| {
        let v = ((c >> shift) & 255) as f64 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(16) + 0.7152 * linear(8) + 0.0722 * linear(0)
}
fn contrast(a: u32, b: u32) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}
fn legible(c: u32, background: u32, ink: u32) -> u32 {
    for amount in (0..=100).step_by(5) {
        let adjusted = mix(c, ink, amount);
        if contrast(adjusted, background) >= 4.5 {
            return adjusted;
        }
    }
    ink
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Palette {
    bg: u32,
    card: u32,
    ink: u32,
    muted: u32,
    edge: u32,
    accent: u32,
    pick: u32,
    pick_ink: u32,
    pick_accent: u32,
    icon: u32,
    icon_ink: u32,
    high: bool,
    dark: bool,
}
fn palette(dark: bool, accent: u32, taskbar_light: bool) -> Palette {
    let (bg, card, ink, muted, edge) = if dark {
        (0x202020, 0x2d2d2d, 0xf8f8f8, 0xc4c4c4, 0x454545)
    } else {
        (0xf3f3f3, 0xffffff, 0x191919, 0x595959, 0xdedede)
    };
    let pick = mix(card, accent, if dark { 21 } else { 13 });
    let (icon, icon_ink) = if taskbar_light {
        (icon::SHELL_BODY, 0xffffff)
    } else {
        (0xffffff, 0)
    };
    Palette {
        bg,
        card,
        ink,
        muted,
        edge,
        accent: legible(accent, bg, ink),
        pick,
        pick_ink: ink,
        pick_accent: legible(accent, pick, ink),
        icon,
        icon_ink,
        high: false,
        dark,
    }
}
fn high_palette(bg: u32, fg: u32, sel: u32, sel_fg: u32) -> Palette {
    Palette {
        bg,
        card: bg,
        ink: fg,
        muted: fg,
        edge: fg,
        accent: fg,
        pick: sel,
        pick_ink: sel_fg,
        pick_accent: sel_fg,
        icon: if luminance(bg) < luminance(fg) {
            0xffffff
        } else {
            0
        },
        icon_ink: if luminance(bg) < luminance(fg) {
            0
        } else {
            0xffffff
        },
        high: true,
        dark: luminance(bg) < luminance(fg),
    }
}

use image::{DynamicImage, ImageDecoder, ImageEncoder, ImageFormat, ImageReader, RgbaImage};
use std::{
    io::{Cursor, Read},
    path::PathBuf,
    sync::Arc,
};
const MAX_SIDE: u32 = 16_384;
const MAX_PIXELS: u64 = 36_000_000;
const MAX_RAW: usize = 144 * 1024 * 1024;
const MAX_PNG: usize = 48 * 1024 * 1024;

const THUMB_W: u32 = 312;
const THUMB_H: u32 = 148;
const TOO_BIG: &str = "Image too large for history.";
const INVALID: &str = "Could not read the copied image.";
const MISSING: &str = "Saved image missing or damaged.";
const IO_ERROR: &str = "Could not save history. Check disk space.";
type ClipResult<T> = Result<T, &'static str>;

#[derive(Clone, Debug)]
struct Picture {
    key: u64,
    w: u32,
    h: u32,
    id: i64,
    secret: vault::Key,
}
#[derive(Clone, Debug)]
enum Entry {
    Text(Arc<str>),
    Image(Arc<Picture>),
}
impl PartialEq for Entry {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Text(a), Self::Text(b)) => a == b,
            (Self::Image(a), Self::Image(b)) => a.key == b.key,
            _ => false,
        }
    }
}
impl From<String> for Entry {
    fn from(s: String) -> Self {
        Self::Text(s.into())
    }
}
impl From<&str> for Entry {
    fn from(s: &str) -> Self {
        Self::Text(s.into())
    }
}
impl PartialEq<&str> for Entry {
    fn eq(&self, s: &&str) -> bool {
        matches!(self,Self::Text(t) if t.as_ref()==*s)
    }
}
impl Entry {
    fn key(&self) -> Option<u64> {
        match self {
            Self::Image(p) => Some(p.key),
            Self::Text(_) => None,
        }
    }
}
enum Snapshot {
    Text(String),
    Encoded(Vec<u8>),
    Dib(Vec<u8>),
    LocalFile(PathBuf),
}
impl Snapshot {
    fn bytes(&self) -> usize {
        match self {
            Self::Text(s) => s.len(),
            Self::Encoded(b) | Self::Dib(b) => b.len(),
            Self::LocalFile(_) => 0,
        }
    }
}
fn image_format(path: &Path) -> Option<ImageFormat> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => Some(ImageFormat::Png),
        "jpeg" | "jpg" => Some(ImageFormat::Jpeg),
        "webp" => Some(ImageFormat::WebP),
        "bmp" => Some(ImageFormat::Bmp),
        _ => None,
    }
}
fn read_limited(path: &Path, limit: usize) -> ClipResult<Vec<u8>> {
    let file = fs::File::open(path).map_err(|_| MISSING)?;
    let meta = file.metadata().map_err(|_| MISSING)?;
    if !meta.is_file() || meta.len() > limit as u64 {
        return Err(TOO_BIG);
    }
    let mut data = Vec::with_capacity(meta.len() as usize);
    file.take(limit as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|_| MISSING)?;
    if data.len() > limit {
        return Err(TOO_BIG);
    }
    Ok(data)
}
fn dimensions(w: u32, h: u32, max_pixels: u64) -> ClipResult<()> {
    if w == 0 || h == 0 {
        return Err(INVALID);
    }
    if w > MAX_SIDE || h > MAX_SIDE || w as u64 * h as u64 > max_pixels {
        return Err(TOO_BIG);
    }
    Ok(())
}
fn limits() -> image::Limits {
    let mut l = image::Limits::default();
    l.max_image_width = Some(MAX_SIDE);
    l.max_image_height = Some(MAX_SIDE);
    l.max_alloc = Some(192 * 1024 * 1024);
    l
}
fn decode_pixels(mut decoder: impl ImageDecoder, max_pixels: u64) -> ClipResult<RgbaImage> {
    let (w, h) = decoder.dimensions();
    dimensions(w, h, max_pixels)?;
    decoder.set_limits(limits()).map_err(|_| TOO_BIG)?;
    if decoder.total_bytes() > 192 * 1024 * 1024 {
        return Err(TOO_BIG);
    }
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(decoder).map_err(|_| INVALID)?;
    img.apply_orientation(orientation);
    Ok(img.into_rgba8())
}
fn decode_blob(b: &[u8], max_pixels: u64) -> ClipResult<RgbaImage> {
    if b.len() > MAX_RAW {
        return Err(TOO_BIG);
    }
    let format = image::guess_format(b).map_err(|_| INVALID)?;
    if !matches!(
        format,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Bmp | ImageFormat::WebP
    ) {
        return Err(INVALID);
    }
    let mut input = ImageReader::with_format(Cursor::new(b), format);
    input.limits(limits());
    decode_pixels(input.into_decoder().map_err(|_| INVALID)?, max_pixels)
}
fn decode_dib(b: &[u8]) -> ClipResult<RgbaImage> {
    if b.len() < 40 || b.len() > MAX_RAW {
        return Err(INVALID);
    }
    let dword = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
    let (header, w, h) = (dword(0) as usize, dword(4), dword(8) as i32);
    if header > b.len() || !matches!(header, 40 | 52 | 56 | 108 | 124) || h == i32::MIN {
        return Err(INVALID);
    }
    let height = h.unsigned_abs();
    dimensions(w, height, MAX_PIXELS)?;
    if b[12..14] != [1, 0] {
        return Err(INVALID);
    }
    let bits = u16::from_le_bytes([b[14], b[15]]);
    let format = dword(16);
    // Read standard clipboard BGR/BGRA directly. RGB32 often carries zero
    // padding in byte 4. Only an explicit alpha mask makes that byte meaningful.
    let masked = bits == 32
        && matches!(format, 3 | 6)
        && b.len() >= 52
        && dword(40) == 0xff0000
        && dword(44) == 0xff00
        && dword(48) == 0xff;
    if (matches!(bits, 24 | 32) && format == 0 || masked) && dword(32) == 0 {
        let alpha = masked
            && ((header >= 56 || (header == 40 && format == 6))
                && b.len() >= 56
                && dword(52) == 0xff000000);
        let mut offset = if header == 40 && masked {
            if format == 6 { 56 } else { 52 }
        } else {
            header
        };
        if header == 124 && matches!(dword(56), 0x4c494e4b | 0x4d424544) && dword(112) > 0 {
            let profile = dword(112) as usize;
            if profile == header {
                offset = profile + dword(116) as usize;
            }
        }
        let bytes = bits as usize / 8;
        let stride = (w as usize * bytes + 3) & !3;
        let pixels = b
            .get(offset..offset + stride * height as usize)
            .ok_or(INVALID)?;
        let mut output = RgbaImage::new(w, height);
        for (y, row) in output.rows_mut().enumerate() {
            let sy = if h > 0 { height as usize - 1 - y } else { y };
            let src = &pixels[sy * stride..(sy + 1) * stride];
            for (pixel, bgr) in row.zip(src.chunks_exact(bytes)) {
                *pixel = image::Rgba([bgr[2], bgr[1], bgr[0], if alpha { bgr[3] } else { 255 }]);
            }
        }
        return Ok(output);
    }
    let decoder = image::codecs::bmp::BmpDecoder::new_without_file_header(Cursor::new(b))
        .map_err(|_| INVALID)?;
    decode_pixels(decoder, MAX_PIXELS)
}
fn encode_dibv5(img: &RgbaImage) -> Vec<u8> {
    let (w, h) = img.dimensions();
    let size = (w * h * 4) as usize;
    let mut out = vec![0u8; 124 + size];
    for (i, n) in [
        (0, 124),
        (4, w),
        (8, h),
        (12, 0x00200001),
        (16, 3),
        (20, size as u32),
        (40, 0x00ff0000),
        (44, 0x0000ff00),
        (48, 0x000000ff),
        (52, 0xff000000),
        (56, 0x73524742),
        (108, 4),
    ] {
        out[i..i + 4].copy_from_slice(&n.to_le_bytes());
    }
    for (dest, src) in out[124..]
        .chunks_exact_mut(w as usize * 4)
        .zip(img.rows().rev())
    {
        for (pixel, rgba) in dest.chunks_exact_mut(4).zip(src) {
            pixel.copy_from_slice(&[rgba[2], rgba[1], rgba[0], rgba[3]]);
        }
    }
    out
}
fn encode_png(img: &RgbaImage) -> ClipResult<Vec<u8>> {
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    let mut data = Vec::new();
    let encoder = PngEncoder::new_with_quality(&mut data, CompressionType::Fast, FilterType::Up);
    encoder
        .write_image(
            img.as_raw(),
            img.width(),
            img.height(),
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|_| INVALID)?;
    if data.len() > MAX_PNG {
        return Err(TOO_BIG);
    }
    Ok(data)
}
fn fit(w: u32, h: u32, mw: u32, mh: u32) -> (u32, u32) {
    if w as u64 * mh as u64 > mw as u64 * h as u64 {
        (
            mw,
            ((h as u64 * mw as u64 + w as u64 / 2) / w as u64).max(1) as u32,
        )
    } else {
        (
            ((w as u64 * mh as u64 + h as u64 / 2) / h as u64).max(1) as u32,
            mh,
        )
    }
}
fn make_thumb(img: &RgbaImage) -> RgbaImage {
    if img.width() <= THUMB_W && img.height() <= THUMB_H {
        return img.clone();
    }
    let (tw, th) = fit(img.width(), img.height(), THUMB_W, THUMB_H);
    image::imageops::thumbnail(img, tw, th)
}
// Windows GDI expects BGRX. Composite only the preview, keeping the
// original image's alpha channel for pasting into image editors.
fn preview_bgr(thumb: &RgbaImage, background: u32) -> Vec<u8> {
    let [_, r, g, b] = background.to_be_bytes();
    let mut result = Vec::with_capacity(thumb.as_raw().len());
    for pixel in thumb.pixels() {
        let a = pixel[3] as u32;
        let blend = |c: u8, bg: u8| ((c as u32 * a + bg as u32 * (255 - a) + 127) / 255) as u8;
        result.extend_from_slice(&[
            blend(pixel[2], b),
            blend(pixel[1], g),
            blend(pixel[0], r),
            255,
        ]);
    }
    result
}
fn fingerprint(bytes: &[u8]) -> u64 {
    use std::hash::{DefaultHasher, Hasher};
    let mut hash = DefaultHasher::new();
    hash.write(bytes);
    hash.finish()
}
fn img_dir(path: &Path) -> PathBuf {
    path.with_file_name("Images")
}
fn img_path(path: &Path, id: u64, thumb: bool) -> PathBuf {
    let suffix = if thumb { ".thumb.png" } else { ".png" };
    img_dir(path).join(format!("clip-{id:016x}{suffix}"))
}
fn restore_picture(path: &Path, pic: &Picture) -> ClipResult<(Vec<u8>, Vec<u8>)> {
    let bytes = pic.bytes(path, false)?;
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(MISSING);
    }
    let img = decode_blob(&bytes, MAX_PIXELS).map_err(|_| MISSING)?;
    if img.dimensions() != (pic.w, pic.h) {
        return Err(MISSING);
    }
    Ok((bytes, encode_dibv5(&img)))
}
fn clipboard_text(raw: &[u8]) -> ClipResult<String> {
    let mut utf: Vec<u16> = raw
        .chunks_exact(2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .take_while(|&c| c != 0)
        .collect();
    let decoded = String::from_utf16(&utf);
    wipe(&mut utf);
    let s = decoded.map_err(|_| "Invalid Unicode on the clipboard.")?;
    if s.len() > MAX_BYTES {
        return Err("Skipped text larger than 2 MB.");
    }
    Ok(s)
}
fn history_permitted(flag: &[u8]) -> bool {
    flag.get(..4) == Some(&[1, 0, 0, 0])
}
// The encrypted index has just two kinds of entries, text and pictures.
// Picture references hold numeric IDs and never arbitrary input paths.
fn add_item(items: &mut Vec<Entry>, item: Entry) {
    if let Some(i) = items.iter().position(|e| e == &item) {
        items.remove(i);
    }
    items.insert(0, item);
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Storage {
    Primary,
    Recovery,
    Memory,
}
struct Archive {
    vault: Option<vault::Vault>,
    storage: Storage,
    path: PathBuf,
    items: Vec<Entry>,
    revision: u64,
}
enum Work {
    Add(Snapshot),
    Clear(u64),
}
impl Work {
    fn bytes(&self) -> usize {
        match self {
            Self::Add(s) => s.bytes(),
            Self::Clear(_) => 0,
        }
    }
}
struct Update {
    revision: u64,
    newest: Option<Entry>,
    cost: usize,
    result: ClipResult<()>,
    cleared: bool,
}
struct Worker {
    requests: Option<std::sync::mpsc::SyncSender<Work>>,
    responses: std::sync::mpsc::Receiver<Update>,
    thread: Option<std::thread::JoinHandle<()>>,
    pending: usize,
    bytes: usize,
}
impl Worker {
    fn start(mut archive: Archive, wake: impl Fn() + Send + 'static) -> io::Result<Self> {
        use std::sync::mpsc;
        let (tx, jobs) = mpsc::sync_channel::<Work>(16);
        let (ready, rx) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("Clipboard history".into())
            .spawn(move || {
                while let Ok(job) = jobs.recv() {
                    let cost = job.bytes();
                    let cleared = matches!(job, Work::Clear(_));
                    let result =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match job {
                            Work::Add(source) => archive.capture(source),
                            Work::Clear(rev) => archive.clear(rev),
                        }))
                        .unwrap_or(Err(INVALID));
                    let update = Update {
                        revision: archive.revision,
                        newest: archive.items.first().cloned(),
                        result,
                        cost,
                        cleared,
                    };
                    if ready.send(update).is_err() {
                        break;
                    }
                    wake();
                }
            })?;
        Ok(Self {
            requests: Some(tx),
            responses: rx,
            thread: Some(thread),
            pending: 0,
            bytes: 0,
        })
    }
    fn submit(&mut self, job: Work) -> ClipResult<()> {
        let cost = job.bytes();
        if self.bytes + cost > 192 * 1024 * 1024 {
            return Err("History busy. Copy the image again.");
        }
        self.requests
            .as_ref()
            .ok_or("History closed.")?
            .try_send(job)
            .map_err(|_| "History busy. Try again.")?;
        self.pending += 1;
        self.bytes += cost;
        Ok(())
    }
    fn poll(&mut self) -> Option<Update> {
        let update = self.responses.try_recv().ok()?;
        self.pending = self.pending.saturating_sub(1);
        self.bytes = self.bytes.saturating_sub(update.cost);
        Some(update)
    }
    fn finish(&mut self) {
        self.requests.take();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.finish();
    }
}

const INDEX_HEADER: &[u8] = b"PrivateClipboard history 6\0";
// Bound individual legacy files only. The current database grows per row.
const MAX_INDEX: usize = MAX_BYTES * 100 * 6 + 4 * 1024 * 1024;
fn wipe<T: Copy + Default>(buf: &mut [T]) {
    for n in buf {
        unsafe {
            std::ptr::write_volatile(n, T::default());
        }
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}
struct Sensitive(Vec<u8>);
impl Drop for Sensitive {
    fn drop(&mut self) {
        wipe(&mut self.0)
    }
}
fn text_to_clipboard(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}
fn display_text(text: &str) -> String {
    // Match the real spacing of a short single line, even around symbols.
    // Only the visual preview of multiline/long entries is condensed.
    if text.chars().take(301).count() <= 300
        && !text.chars().any(char::is_control)
        && !text.trim().is_empty()
    {
        text.to_owned()
    } else {
        preview(text)
    }
}
fn resume_at(x: i32, y: i32, paused: bool, settings: bool) -> bool {
    paused && !settings && (180..297).contains(&x) && (10..43).contains(&y)
}
fn open_index(buf: &mut [u8]) -> ClipResult<Sensitive> {
    #[cfg(windows)]
    {
        win::open_data(buf)
    }
    #[cfg(all(test, not(windows)))]
    {
        Ok(Sensitive(buf.to_vec()))
    }
    #[cfg(all(not(test), not(windows)))]
    {
        let _ = buf;
        Err("Windows is required to open history.")
    }
}
#[cfg(test)]
fn write_index(path: &Path, protected: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let temp = path.with_extension("tray.tmp");
    let write = || -> io::Result<()> {
        let mut file = fs::File::create(&temp)?;
        file.write_all(INDEX_HEADER)?;
        file.write_all(protected)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)
    };
    let result = write();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}
// Read the app's previous format only on first upgrade. All imported
// values become ordinary text with no special metadata, order or timers.
fn legacy_texts(raw: &[u8]) -> ClipResult<Vec<Entry>> {
    const BAD: &str = "Could not read old entries.";
    let payload = raw.strip_prefix(b"PrivateClipboard pins 1\0").ok_or(BAD)?;
    let (count, mut rest) = payload.split_first_chunk::<4>().ok_or(BAD)?;
    let count = u32::from_le_bytes(*count) as usize;
    if count > rest.len() / 6 {
        return Err(BAD);
    }
    let mut items = Vec::new();
    for _ in 0..count {
        let (length, body) = rest.split_first_chunk::<2>().ok_or(BAD)?;
        let len = u16::from_le_bytes(*length) as usize;
        if !(2..=129).contains(&len) || body.len() < len * 2 {
            return Err(BAD);
        }
        let data = &body[..len * 2];
        if !data.ends_with(&[0, 0]) || data[..len * 2 - 2].chunks_exact(2).any(|c| c == [0, 0]) {
            return Err(BAD);
        }
        items.push(Entry::from(clipboard_text(data)?));
        rest = &body[len * 2..];
    }
    if !rest.is_empty() {
        return Err(BAD);
    }
    Ok(items)
}
type OpenOldFile = fn(&mut [u8]) -> ClipResult<Sensitive>;
// A failed migration must never prevent the message loop from starting.
// Retry temporary share/DPAPI errors. Use a separate index AND picture folder
// if they persist. Never fall back to stale legacy data after a DPAPI error.
fn retry_open<T, E>(
    mut attempt: impl FnMut() -> Result<T, E>,
    mut delay: impl FnMut(u64),
) -> Result<T, E> {
    for ms in [80, 240, 480] {
        if let Ok(v) = attempt() {
            return Ok(v);
        }
        delay(ms);
    }
    attempt()
}
fn load_for_launch(
    dir: &Path,
    open_old: OpenOldFile,
    delay: impl FnMut(u64),
) -> (Archive, &'static str) {
    let primary = dir.join("history.dpapi");
    let start = || {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        Archive::upgrade(primary.clone(), open_old)
    };
    if let Ok(result) = retry_open(start, delay) {
        return result;
    }
    let separate = dir.join("Recovery");
    let path = separate.join("history.dpapi");
    if fs::create_dir_all(&separate).is_ok()
        && let Ok((mut archive, _)) = Archive::upgrade(path.clone(), open_old)
    {
        archive.storage = Storage::Recovery;
        return (archive, "Recovery history · Original file left intact.");
    }
    (
        Archive {
            vault: None,
            storage: Storage::Memory,
            path,
            items: Vec::new(),
            revision: 0,
        },
        "Storage unavailable. Text only this session.",
    )
}
fn launch_preferences(dir: &Path) -> (Preferences, bool) {
    match Preferences::load(dir) {
        Ok(p) => (p, true),
        Err(_) => (
            Preferences {
                paused: true,
                updates: Default::default(),
                win_v: fs::read(dir.join("preferences.json"))
                    .ok()
                    .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
                    .and_then(|v| v["win_v"].as_bool())
                    .unwrap_or(true),
            },
            false,
        ),
    }
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum SignIn {
    Off,
    Here,
    Elsewhere,
    Unknown,
}
impl SignIn {
    fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Here => "On",
            Self::Elsewhere => "Fix",
            Self::Unknown => "Check",
        }
    }
    fn offer_repair(self, tray: bool) -> bool {
        !tray && self == Self::Elsewhere
    }
}
// Compare the entire command, not just the registry value's existence.
// Recognize only this app's quoted executable plus its own --tray flag.
fn classify_command(command: &str, exe: &str) -> SignIn {
    let command = command.trim();
    if command.is_empty() {
        return SignIn::Off;
    }
    let Some(path) = command
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix("\" --tray"))
    else {
        return SignIn::Unknown;
    };
    if path.contains('"') || path.is_empty() {
        return SignIn::Unknown;
    }
    if path.eq_ignore_ascii_case(exe) {
        return SignIn::Here;
    }
    if path
        .rsplit(['\\', '/'])
        .next()
        .is_some_and(|n| n.eq_ignore_ascii_case("clipboard_tray.exe"))
    {
        SignIn::Elsewhere
    } else {
        SignIn::Unknown
    }
}
const WM_POWERBROADCAST: u32 = 0x218;
const WM_WTSSESSION_CHANGE: u32 = 0x2b1;
fn shell_resumed(msg: u32, detail: usize, taskbar: u32) -> bool {
    matches!(
        (msg, detail),
        (WM_POWERBROADCAST, 6 | 7 | 18) | (WM_WTSSESSION_CHANGE, 8)
    ) || (taskbar >= 0xc000 && msg == taskbar)
}
// Separate lifecycle policy from the OS handles so it can be regression-tested.
fn renew_binding<T>(
    slot: &mut Option<T>,
    wanted: bool,
    force: bool,
    stop: impl FnOnce(T),
    start: impl FnOnce() -> Option<T>,
) -> bool {
    if (force || !wanted)
        && let Some(old) = slot.take()
    {
        stop(old)
    }
    if wanted && slot.is_none() {
        *slot = start()
    }
    wanted && slot.is_none()
}

fn line_break(s: &[u16], fit: usize) -> usize {
    let end = fit.min(s.len());
    if end > 0 && (0xd800..=0xdbff).contains(&s[end - 1]) {
        end - 1
    } else {
        end
    }
}

// A live row belongs to one foreground request, never to the history worker.
// Only an explicit click, Enter, or paste in the list may save the row.
struct CurrentRow {
    sequence: u32,
    text: String,
}
impl Drop for CurrentRow {
    fn drop(&mut self) {
        // SAFETY: zeroing all bytes leaves a valid UTF-8 string.
        unsafe { wipe(self.text.as_bytes_mut()) }
    }
}
#[derive(Default)]
struct LiveView {
    row: Option<CurrentRow>,
    pending: Option<(u32, u8)>,
}
impl LiveView {
    fn reset(&mut self) {
        self.pending = None;
        self.row = None;
    }
    fn request(&mut self, seq: u32) {
        self.reset();
        if seq != 0 {
            self.pending = Some((seq, 0));
        }
    }
    fn may_read(&mut self, seq: u32, focused: bool) -> bool {
        if self.pending.is_none_or(|(saved, _)| saved != seq) {
            self.pending = None;
            return false;
        }
        focused
    }
    fn retry(&mut self) -> Option<u32> {
        let (seq, n) = self.pending?;
        if n >= 6 {
            self.pending = None;
            return None;
        }
        self.pending = Some((seq, n + 1));
        Some((n as u32 + 1) * 35)
    }
    fn present(&mut self, seq: u32, focused: bool, text: String, saved: &[Entry]) {
        let same = self.pending.take().is_some_and(|(id, _)| id == seq);
        let candidate = CurrentRow {
            sequence: seq,
            text,
        };
        if same
            && focused
            && !candidate.text.is_empty()
            && !matches!(saved.first(),Some(Entry::Text(t)) if t.as_ref()==candidate.text)
        {
            self.row = Some(candidate);
        }
    }
    fn changed(&mut self, seq: u32) -> bool {
        if self.pending.is_some_and(|(id, _)| id != seq) {
            self.pending = None;
        }
        if self.row.as_ref().is_some_and(|item| item.sequence != seq) {
            self.row = None;
            return true;
        }
        false
    }
    fn count(&self, saved: usize) -> usize {
        saved + usize::from(self.row.is_some())
    }
    fn at(&self, index: usize, revision: u64) -> Target {
        match (&self.row, index) {
            (Some(item), 0) => Target::Current(item.sequence),
            (Some(_), i) => Target::Entry(i - 1, revision),
            (None, i) => Target::Entry(i, revision),
        }
    }
    fn selection(&self, id: u32, actual: u32, focused: bool) -> Option<String> {
        let current = self.row.as_ref()?;
        (focused && id != 0 && actual == id && current.sequence == id).then(|| current.text.clone())
    }
}

#[cfg(windows)]
fn main() {
    win::main();
}
#[cfg(all(not(windows), not(test)))]
fn main() {
    eprintln!("Private Clipboard runs on Windows 11 x64.");
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::{
        cell::{Cell, RefCell},
        mem::{size_of, zeroed},
        os::windows::ffi::OsStrExt,
        ptr::null,
        sync::mpsc,
        thread,
    };

    // Win32 ABI. Windows handles have pointer width even on 64-bit Windows.
    type H = isize;
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Point {
        x: i32,
        y: i32,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Rect {
        l: i32,
        t: i32,
        r: i32,
        b: i32,
    }
    #[repr(C)]
    struct Monitor {
        size: u32,
        bounds: Rect,
        work: Rect,
        flags: u32,
    }
    #[repr(C)]
    struct Msg {
        hwnd: H,
        msg: u32,
        w: usize,
        l: isize,
        time: u32,
        pt: Point,
        private: u32,
    }
    #[repr(C)]
    struct Paint {
        dc: H,
        erase: i32,
        rect: Rect,
        restore: i32,
        update: i32,
        bytes: [u8; 32],
    }
    #[repr(C)]
    struct Class {
        size: u32,
        style: u32,
        proc: unsafe extern "system" fn(H, u32, usize, isize) -> isize,
        cls_extra: i32,
        wnd_extra: i32,
        instance: H,
        icon: H,
        cursor: H,
        background: H,
        menu: *const u16,
        name: *const u16,
        small_icon: H,
    }
    #[repr(C)]
    struct Tray {
        size: u32,
        hwnd: H,
        id: u32,
        flags: u32,
        callback: u32,
        icon: H,
        tip: [u16; 128],
        state: u32,
        mask: u32,
        info: [u16; 256],
        version: u32,
        title: [u16; 64],
        info_flags: u32,
        guid: [u32; 4],
        balloon: H,
    }
    #[cfg(target_pointer_width = "64")]
    const _: () = {
        assert!(size_of::<Tray>() == 976);
        assert!(size_of::<Class>() == 80);
        assert!(size_of::<Paint>() == 72);
        assert!(size_of::<Msg>() == 48);
    };
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> H;
        fn CreateMutexW(sa: H, owner: i32, name: *const u16) -> H;
        fn GetLastError() -> u32;
        fn CloseHandle(h: H) -> i32;
    }
    #[repr(C)]
    struct TrayId {
        size: u32,
        hwnd: H,
        id: u32,
        guid: [u32; 4],
    }
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn Shell_NotifyIconGetRect(id: *const TrayId, rect: *mut Rect) -> i32;
        fn Shell_NotifyIconW(op: u32, data: *const Tray) -> i32;
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetProcessDPIAware() -> i32;
        fn GetDpiForSystem() -> u32;
        fn RegisterClassExW(c: *const Class) -> u16;
        fn CreateWindowExW(
            ex: u32,
            cls: *const u16,
            title: *const u16,
            style: u32,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            parent: H,
            menu: H,
            inst: H,
            param: H,
        ) -> H;
        fn GetClassNameW(h: H, name: *mut u16, count: i32) -> i32;
        fn WindowFromPoint(pt: Point) -> H;
        fn GetAncestor(h: H, flag: u32) -> H;
        fn FindWindowW(cls: *const u16, name: *const u16) -> H;
        fn DefWindowProcW(h: H, m: u32, w: usize, l: isize) -> isize;
        fn GetMessageW(m: *mut Msg, h: H, lo: u32, hi: u32) -> i32;
        fn TranslateMessage(m: *const Msg) -> i32;
        fn DispatchMessageW(m: *const Msg) -> isize;
        fn PostQuitMessage(exit: i32);
        fn PostMessageW(h: H, msg: u32, w: usize, l: isize) -> i32;
        fn RegisterWindowMessageW(s: *const u16) -> u32;
        fn DestroyWindow(h: H) -> i32;
        fn IsWindowVisible(h: H) -> i32;
        fn ShowWindow(h: H, cmd: i32) -> i32;
        fn SetWindowPos(h: H, after: H, x: i32, y: i32, width: i32, height: i32, flags: u32)
        -> i32;
        fn SetForegroundWindow(h: H) -> i32;
        fn GetForegroundWindow() -> H;
        fn GetFocus() -> H;
        fn SetFocus(h: H) -> H;
        fn ScreenToClient(h: H, pt: *mut Point) -> i32;
        fn SetCursor(cursor: H) -> H;
        fn GetKeyState(key: i32) -> i16;
        fn GetCursorPos(p: *mut Point) -> i32;
        fn MonitorFromPoint(p: Point, flags: u32) -> H;
        fn GetMonitorInfoW(mon: H, m: *mut Monitor) -> i32;
        fn GetSystemMetrics(index: i32) -> i32;
        fn LoadImageW(
            instance: H,
            name: *const u16,
            kind: u32,
            width: i32,
            height: i32,
            flags: u32,
        ) -> H;
        fn LoadCursorW(inst: H, id: *const u16) -> H;
        fn CreateIcon(
            inst: H,
            w: i32,
            h: i32,
            planes: u8,
            bits: u8,
            and: *const u8,
            xor: *const u8,
        ) -> H;
        fn DestroyIcon(icon: H) -> i32;
        fn MessageBoxW(h: H, text: *const u16, title: *const u16, kind: u32) -> i32;
        fn AddClipboardFormatListener(h: H) -> i32;
        fn RemoveClipboardFormatListener(h: H) -> i32;
        fn GetClipboardOwner() -> H;
        fn GetClipboardSequenceNumber() -> u32;
        fn RegisterClipboardFormatW(name: *const u16) -> u32;
        fn IsClipboardFormatAvailable(format: u32) -> i32;
        fn RegisterHotKey(h: H, id: i32, mods: u32, key: u32) -> i32;
        fn UnregisterHotKey(h: H, id: i32) -> i32;
        fn SetTimer(h: H, id: usize, ms: u32, callback: usize) -> usize;
        fn KillTimer(h: H, id: usize) -> i32;
        fn InvalidateRect(h: H, r: *const Rect, erase: i32) -> i32;
        fn BeginPaint(h: H, p: *mut Paint) -> H;
        fn EndPaint(h: H, p: *const Paint) -> i32;
        fn FillRect(dc: H, r: *const Rect, brush: H) -> i32;
        fn DrawTextW(dc: H, text: *const u16, len: i32, r: *mut Rect, flags: u32) -> i32;
    }
    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateCompatibleDC(dc: H) -> H;
        fn CreateCompatibleBitmap(dc: H, width: i32, height: i32) -> H;
        fn SelectObject(dc: H, obj: H) -> H;
        fn CreateSolidBrush(color: u32) -> H;
        fn DeleteObject(obj: H) -> i32;
        fn DeleteDC(dc: H) -> i32;
        fn BitBlt(
            dest: H,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            src: H,
            sx: i32,
            sy: i32,
            op: u32,
        ) -> i32;
        fn SetBkMode(dc: H, mode: i32) -> i32;
        fn SetTextColor(dc: H, c: u32) -> u32;
        fn SetBkColor(dc: H, c: u32) -> u32;
        fn SetDCBrushColor(dc: H, c: u32) -> u32;
        fn CreateFontW(
            height: i32,
            width: i32,
            esc: i32,
            orient: i32,
            weight: i32,
            italic: u32,
            underline: u32,
            strike: u32,
            charset: u32,
            out: u32,
            clip: u32,
            quality: u32,
            family: u32,
            face: *const u16,
        ) -> H;
    }

    const CLASS: &str = "PrivateClipboard.Rust.Tray.1";
    const TRAY_MSG: u32 = 0x8001;
    const REOPEN: u32 = 0x8002;
    const BLUR: u32 = 0x8003;
    const TOGGLE: u32 = 0x8004;
    const REFRESH: u32 = 0x8005;
    const VERSION_PROPERTY: &str = "PrivateClipboard.Resume19";
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }
    fn notice(s: &str) {
        unsafe {
            MessageBoxW(0, wide(s).as_ptr(), wide(NAME).as_ptr(), 0x10030);
        }
    }
    #[repr(C)]
    struct HighContrast {
        size: u32,
        bits: u32,
        scheme: H,
    }
    #[repr(C)]
    struct Guid(u32, u16, u16, [u8; 8]);
    #[repr(C)]
    #[derive(Default)]
    struct Color {
        a: u8,
        r: u8,
        g: u8,
        b: u8,
    }
    #[repr(C)]
    struct Inspectable {
        vtable: *const InspectVTable,
    }
    #[repr(C)]
    struct InspectVTable {
        query:
            unsafe extern "system" fn(*mut Inspectable, *const Guid, *mut *mut Inspectable) -> i32,
        add_ref: usize,
        release: unsafe extern "system" fn(*mut Inspectable) -> u32,
        remaining: [usize; 3],
    }
    #[repr(C)]
    struct Settings3VTable {
        base: InspectVTable,
        color: unsafe extern "system" fn(*mut Inspectable, i32, *mut Color) -> i32,
    }
    #[link(name = "runtimeobject")]
    unsafe extern "system" {
        fn RoInitialize(kind: u32) -> i32;
        fn RoUninitialize();
        fn WindowsCreateString(text: *const u16, count: u32, result: *mut H) -> i32;
        fn WindowsDeleteString(s: H) -> i32;
        fn RoActivateInstance(name: H, result: *mut *mut Inspectable) -> i32;
    }
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegGetValueW(
            h: H,
            key: *const u16,
            name: *const u16,
            flags: u32,
            kind: *mut u32,
            ptr: *mut u8,
            n: *mut u32,
        ) -> i32;
        fn RegSetKeyValueW(
            h: H,
            key: *const u16,
            name: *const u16,
            kind: u32,
            ptr: *const u8,
            n: u32,
        ) -> i32;
        fn RegDeleteKeyValueW(h: H, key: *const u16, name: *const u16) -> i32;
    }
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmGetColorizationColor(color: *mut u32, opaque: *mut i32) -> i32;
        fn DwmSetWindowAttribute(h: H, attr: u32, val: *const i32, n: u32) -> i32;
    }
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            h: H,
            op: *const u16,
            file: *const u16,
            args: *const u16,
            dir: *const u16,
            cmd: i32,
        ) -> H;
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetSysColor(index: i32) -> u32;
        fn SystemParametersInfoW(action: u32, n: u32, data: *mut HighContrast, flags: u32) -> i32;
        fn SetPropW(h: H, key: *const u16, val: H) -> i32;
        fn GetPropW(h: H, key: *const u16) -> H;
        fn RemovePropW(h: H, key: *const u16) -> H;
        fn SetCapture(h: H) -> H;
        fn ReleaseCapture() -> i32;
        fn SetProcessDpiAwarenessContext(ctx: H) -> i32;
    }
    #[link(name = "shcore")]
    unsafe extern "system" {
        fn GetDpiForMonitor(mon: H, kind: u32, x: *mut u32, y: *mut u32) -> i32;
    }

    const HKCU: H = 0x80000001u32 as i32 as isize;
    const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const RUN_NAME: &str = "PrivateClipboard.Rust.Tray";
    unsafe fn preference(name: &str) -> Option<bool> {
        let (mut value, mut n) = (0u32, 4u32);
        let ok = RegGetValueW(
            HKCU,
            wide(PERSONALIZE).as_ptr(),
            wide(name).as_ptr(),
            16,
            std::ptr::null_mut(),
            (&mut value as *mut u32).cast(),
            &mut n,
        );
        (ok == 0 && n == 4).then_some(value != 0)
    }
    // Only called when the user explicitly changes Start at sign-in.
    unsafe fn set_startup(on: bool) -> Result<(), String> {
        let (key, name) = (wide(RUN_KEY), wide(RUN_NAME));
        let res = if on {
            let file = std::env::current_exe().map_err(|e| e.to_string())?;
            let mut command = vec![34u16];
            command.extend(file.as_os_str().encode_wide());
            command.extend(wide("\" --tray"));
            if command.len() > 260 {
                return Err("Move the app to a shorter folder path.".into());
            }
            RegSetKeyValueW(
                HKCU,
                key.as_ptr(),
                name.as_ptr(),
                1,
                command.as_ptr().cast(),
                (2 * command.len()) as u32,
            )
        } else {
            RegDeleteKeyValueW(HKCU, key.as_ptr(), name.as_ptr())
        };
        if res == 0 || (!on && res == 2) {
            Ok(())
        } else {
            Err(format!("Startup setting failed (Windows error {res})."))
        }
    }
    unsafe fn sign_in() -> SignIn {
        let mut raw = [0u16; 1024];
        let mut n = std::mem::size_of_val(&raw) as u32;
        let result = RegGetValueW(
            HKCU,
            wide(RUN_KEY).as_ptr(),
            wide(RUN_NAME).as_ptr(),
            2,
            std::ptr::null_mut(),
            raw.as_mut_ptr().cast(),
            &mut n,
        );
        if result == 2 {
            return SignIn::Off;
        }
        if result != 0 || n % 2 != 0 || n as usize > std::mem::size_of_val(&raw) {
            return SignIn::Unknown;
        }
        let Ok(file) = std::env::current_exe() else {
            return SignIn::Unknown;
        };
        let Ok(value) = String::from_utf16(&raw[..n as usize / 2]) else {
            return SignIn::Unknown;
        };
        classify_command(value.trim_end_matches('\0'), &file.to_string_lossy())
    }

    // Repair only on an explicit yes from a manual launch. No setting is
    // enabled for users who disabled startup, and no other Run entries change.
    unsafe fn offer_startup_repair(h: H) {
        let Ok(file) = std::env::current_exe() else {
            return;
        };
        let msg = format!(
            "Start at sign-in points to another copy of Private Clipboard.\n\nUse this copy instead?\n{}\n\nKeep this file in its current folder after choosing Yes.",
            file.display()
        );
        with_app(|a| a.modal = true);
        let yes = MessageBoxW(h, wide(&msg).as_ptr(), wide(NAME).as_ptr(), 0x124) == 6;
        with_app(|a| a.modal = false);
        if yes && sign_in() == SignIn::Elsewhere {
            if let Err(e) = set_startup(true) {
                notice(&e)
            }
            with_app(|a| a.startup = sign_in());
        }
    }

    // Windows.UI.ViewManagement.UISettings supplies the actual app foreground and
    // accent. Release both COM interfaces on this same UI thread.
    unsafe fn ui_colors() -> Option<(bool, u32)> {
        let class = wide("Windows.UI.ViewManagement.UISettings");
        let mut string = 0;
        if WindowsCreateString(class.as_ptr(), (class.len() - 1) as u32, &mut string) < 0 {
            return None;
        }
        let mut obj = std::ptr::null_mut();
        let hr = RoActivateInstance(string, &mut obj);
        WindowsDeleteString(string);
        if hr < 0 || obj.is_null() {
            return None;
        }
        let vt = &*(*obj).vtable;
        let iid = Guid(
            0x03021be4,
            0x5254,
            0x4781,
            [0x81, 0x94, 0x51, 0x68, 0xf7, 0xd0, 0x6d, 0x7b],
        );
        let mut settings = std::ptr::null_mut();
        let hr = (vt.query)(obj, &iid, &mut settings);
        (vt.release)(obj);
        if hr < 0 || settings.is_null() {
            return None;
        }
        let api = &*(*settings).vtable.cast::<Settings3VTable>();
        let mut foreground = Color::default();
        let mut accent = Color::default();
        let ok = (api.color)(settings, 1, &mut foreground) >= 0
            && (api.color)(settings, 5, &mut accent) >= 0;
        (api.base.release)(settings);
        let dark = 5 * foreground.g as u32 + 2 * foreground.r as u32 + foreground.b as u32 > 1024;
        let accent = u32::from_be_bytes([0, accent.r, accent.g, accent.b]);
        ok.then_some((dark, accent))
    }
    unsafe fn theme() -> Palette {
        let mut hc = HighContrast {
            size: size_of::<HighContrast>() as u32,
            bits: 0,
            scheme: 0,
        };
        if SystemParametersInfoW(0x42, hc.size, &mut hc, 0) != 0 && hc.bits & 1 != 0 {
            let sys = |i| rgb(GetSysColor(i));
            return high_palette(sys(5), sys(8), sys(13), sys(14));
        }
        let (default_dark, accent) = ui_colors().unwrap_or_else(|| {
            let (mut argb, mut opaque) = (0, 0);
            if DwmGetColorizationColor(&mut argb, &mut opaque) < 0 {
                argb = 0x737373;
            }
            (false, argb & 0xffffff)
        });
        let dark = preference("AppsUseLightTheme")
            .map(|light| !light)
            .unwrap_or(default_dark);
        palette(
            dark,
            accent,
            preference("SystemUsesLightTheme").unwrap_or(!dark),
        )
    }
    unsafe fn frame(h: H, p: Palette) {
        let dark = i32::from(p.dark && !p.high);
        let corners = if p.high { 1 } else { 2 };
        DwmSetWindowAttribute(h, 20, &dark, 4);
        DwmSetWindowAttribute(h, 33, &corners, 4);
    }
    unsafe fn refresh_theme(h: H) {
        let colors = theme();
        if with_app(|a| a.colors == colors).unwrap_or(true) {
            return;
        }
        frame(h, colors);
        let replacement = clipboard_icon(GetModuleHandleW(null()), colors);
        let old = with_app(|a| {
            a.colors = colors;
            if replacement != 0 {
                std::mem::replace(&mut a.icon, replacement)
            } else {
                0
            }
        })
        .unwrap_or(replacement);
        if old != 0 {
            notify(h, 1);
            DestroyIcon(old);
        }
        if let Some(edit) = with_app(|a| a.field.hwnd) {
            InvalidateRect(edit, null(), 1);
        }
        redraw(h);
    }
    // The Windows shell normally owns Win+V. Prefer a standard registration.
    // Only on conflict, install a desktop shortcut filter on a dedicated pump, so
    // painting, slow clipboard owners and disk writes never block keyboard delivery.
    #[repr(C)]
    struct KeyEvent {
        key: u32,
        scan: u32,
        flags: u32,
        time: u32,
        extra: usize,
    }
    #[repr(C)]
    struct Input {
        kind: u32,
        #[cfg(target_pointer_width = "64")]
        align: u32,
        key: u16,
        scan: u16,
        flags: u32,
        time: u32,
        extra: usize,
        unused: [u32; 2],
    }
    #[cfg(target_pointer_width = "64")]
    const _: () = {
        assert!(size_of::<Input>() == 40);
        assert!(size_of::<KeyEvent>() == 24);
    };
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThreadId() -> u32;
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetWindowsHookExW(
            kind: i32,
            callback: unsafe extern "system" fn(i32, usize, isize) -> isize,
            module: H,
            thread: u32,
        ) -> H;
        fn UnhookWindowsHookEx(hook: H) -> i32;
        fn CallNextHookEx(hook: H, code: i32, w: usize, l: isize) -> isize;
        fn GetAsyncKeyState(key: i32) -> i16;
        fn PostThreadMessageW(thread: u32, msg: u32, w: usize, l: isize) -> i32;
        fn PeekMessageW(msg: *mut Msg, h: H, min: u32, max: u32, remove: u32) -> i32;
        fn SendInput(n: u32, input: *const Input, size: i32) -> u32;
    }
    thread_local! {
        static TARGET:Cell<H>=const{Cell::new(0)};
        static CHORD:Cell<WinV>=const{Cell::new(WinV{swallowed:false})};
    }
    // After consuming V, Windows might interpret the remaining Windows key as a
    // tap of Start. A down/up pair for unassigned VK_E8 prevents that. No text
    // or paste commands are generated, and no real modifier is released.
    unsafe fn mask_start() {
        let make = |flags| {
            let mut i: Input = zeroed();
            i.kind = 1;
            i.key = 0xe8;
            i.flags = flags;
            i
        };
        let mask = [make(0), make(2)];
        if SendInput(2, mask.as_ptr(), size_of::<Input>() as i32) == 1 {
            SendInput(1, &mask[1], size_of::<Input>() as i32);
        }
    }
    unsafe extern "system" fn win_v_filter(code: i32, w: usize, l: isize) -> isize {
        if code == 0 && l != 0 && matches!(w, 0x100 | 0x101 | 0x104 | 0x105) {
            let input = &*(l as *const KeyEvent);
            // Ignore injected input and all other keys. Check only the state of
            // modifiers that were already down before the physical V event.
            if is_physical_v(input.key, input.flags) {
                let held = |key| GetAsyncKeyState(key) < 0;
                let win = held(0x5b) || held(0x5c);
                let extra = held(0x10) || held(0x11) || held(0x12);
                let mut state = CHORD.take();
                let result = state.handle(input.key, input.flags & 0x80 != 0, win, extra);
                CHORD.set(state);
                match result {
                    KeyAction::Pass => {}
                    KeyAction::Consume => return 1,
                    KeyAction::Toggle => {
                        let target = TARGET.get();
                        if target != 0 && PostMessageW(target, TOGGLE, 0, 0) != 0 {
                            mask_start();
                            return 1;
                        }
                        CHORD.set(WinV::default());
                    }
                }
            }
        }
        CallNextHookEx(0, code, w, l)
    }
    enum Shortcut {
        Registered,
        Filter(u32, thread::JoinHandle<()>),
    }
    impl Shortcut {
        unsafe fn start(h: H) -> Option<Self> {
            if RegisterHotKey(h, 2, 0x4008, V_KEY) != 0 {
                return Some(Self::Registered);
            }
            let (tx, rx) = mpsc::sync_channel(0);
            let handle = thread::Builder::new()
                .name("Win+V".into())
                .spawn(move || {
                    let mut m: Msg = zeroed();
                    PeekMessageW(&mut m, 0, 0, 0, 0);
                    TARGET.set(h);
                    let hook = SetWindowsHookExW(13, win_v_filter, GetModuleHandleW(null()), 0);
                    if hook == 0 {
                        return;
                    }
                    if tx.send(GetCurrentThreadId()).is_ok() {
                        while GetMessageW(&mut m, 0, 0, 0) > 0 {
                            TranslateMessage(&m);
                            DispatchMessageW(&m);
                        }
                    }
                    TARGET.set(0);
                    UnhookWindowsHookEx(hook);
                })
                .ok()?;
            match rx.recv_timeout(std::time::Duration::from_secs(3)) {
                Ok(id) => Some(Self::Filter(id, handle)),
                Err(_) => None,
            }
        }
        unsafe fn stop(self, h: H) {
            match self {
                Self::Registered => {
                    UnregisterHotKey(h, 2);
                }
                Self::Filter(id, handle) => {
                    if PostThreadMessageW(id, 0x12, 0, 0) != 0 {
                        let _ = handle.join();
                    }
                }
            }
        }
    }
    const WM_READY: u32 = 0x8006;
    const CF_DIB: u32 = 8;
    const CF_UNICODETEXT: u32 = 13;
    const CF_HDROP: u32 = 15;
    const CF_DIBV5: u32 = 17;
    const BUSY: &str = "Clipboard busy. Try again.";
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalSize(mem: H) -> usize;
        fn GlobalLock(mem: H) -> *mut u8;
        fn GlobalUnlock(mem: H) -> i32;
        fn GlobalAlloc(flags: u32, bytes: usize) -> H;
        fn GlobalFree(mem: H) -> H;
        fn GetDriveTypeW(path: *const u16) -> u32;
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenClipboard(owner: H) -> i32;
        fn CloseClipboard() -> i32;
        fn EmptyClipboard() -> i32;
        fn GetClipboardData(format: u32) -> H;
        fn SetClipboardData(format: u32, mem: H) -> H;
    }
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn DragQueryFileW(drop: H, index: u32, out: *mut u16, count: u32) -> u32;
    }
    struct Open;
    impl Open {
        unsafe fn new(h: H) -> ClipResult<Self> {
            if OpenClipboard(h) == 0 {
                Err(BUSY)
            } else {
                Ok(Self)
            }
        }
        unsafe fn has(&self, format: u32) -> bool {
            format != 0 && IsClipboardFormatAvailable(format) != 0
        }
        unsafe fn read(&self, format: u32, limit: usize) -> ClipResult<Vec<u8>> {
            let handle = GetClipboardData(format);
            if handle == 0 {
                return Err(BUSY);
            }
            let n = GlobalSize(handle);
            if n == 0 {
                return Err(INVALID);
            }
            if n > limit {
                return Err(TOO_BIG);
            }
            let data = GlobalLock(handle);
            if data.is_null() {
                return Err(BUSY);
            }
            let copy = std::slice::from_raw_parts(data, n).to_vec();
            GlobalUnlock(handle);
            Ok(copy)
        }
        unsafe fn copied_file(&self) -> Option<PathBuf> {
            use std::os::windows::ffi::OsStringExt;
            let drop = GetClipboardData(CF_HDROP);
            if drop == 0 || DragQueryFileW(drop, u32::MAX, std::ptr::null_mut(), 0) != 1 {
                return None;
            }
            let n = DragQueryFileW(drop, 0, std::ptr::null_mut(), 0);
            if !(4..=32767).contains(&n) {
                return None;
            }
            let mut s = vec![0u16; n as usize + 1];
            if DragQueryFileW(drop, 0, s.as_mut_ptr(), n + 1) != n {
                return None;
            }
            // Ignore UNC/device paths, alternate data streams and non-image files.
            if !matches!(s[0],65..=90|97..=122) || s[1] != 58 || s[2] != 92 || s[3..].contains(&58)
            {
                return None;
            }
            let path = PathBuf::from(std::ffi::OsString::from_wide(&s[..n as usize]));
            image_format(&path)?;
            Some(path)
        }
        unsafe fn paste_text(&self) -> ClipResult<String> {
            if !self.has(CF_UNICODETEXT) {
                return Err("No text to paste.");
            }
            let raw = Sensitive(self.read(CF_UNICODETEXT, MAX_BYTES * 2 + 64).map_err(|e| {
                if e == TOO_BIG {
                    "Skipped text larger than 2 MB."
                } else {
                    e
                }
            })?);
            let text = clipboard_text(&raw.0)?;
            if text.is_empty() {
                return Err("No text to paste.");
            }
            Ok(text)
        }
        unsafe fn excluded(&self, formats: [u32; 4]) -> ClipResult<bool> {
            let [exclude, policy, ignore, concealed] = formats;
            if [exclude, ignore, concealed]
                .into_iter()
                .any(|fmt| self.has(fmt))
            {
                return Ok(true);
            }
            if !self.has(policy) {
                return Ok(false);
            }
            match self.read(policy, 128) {
                Ok(bytes) => Ok(!history_permitted(&bytes)),
                Err(BUSY) => Err(BUSY),
                Err(_) => Ok(true),
            }
        }
        unsafe fn snapshot(&self, a: &App) -> ClipResult<Option<Snapshot>> {
            if self.excluded(a.skip)? {
                return Ok(None);
            }
            // Prefer image bits over a URL or description bundled by a browser.
            for fmt in [a.png, a.mime_png] {
                if self.has(fmt)
                    && let Ok(b) = self.read(fmt, MAX_RAW)
                    && b.starts_with(b"\x89PNG\r\n\x1a\n")
                {
                    return Ok(Some(Snapshot::Encoded(b)));
                }
            }
            let mut issue = None;
            for fmt in [CF_DIBV5, CF_DIB] {
                if !self.has(fmt) {
                    continue;
                }
                match self.read(fmt, MAX_RAW) {
                    Ok(b) if b.len() >= 40 => return Ok(Some(Snapshot::Dib(b))),
                    Ok(_) => issue = Some(INVALID),
                    Err(e) => issue = Some(e),
                }
            }
            if self.has(CF_HDROP)
                && let Some(path) = self.copied_file()
            {
                return Ok(Some(Snapshot::LocalFile(path)));
            }
            if let Some(e) = issue {
                return Err(e);
            }
            if self.has(CF_UNICODETEXT) {
                return Ok(Some(Snapshot::Text(self.paste_text()?)));
            }
            Ok(None)
        }
    }
    impl Drop for Open {
        fn drop(&mut self) {
            unsafe {
                CloseClipboard();
            }
        }
    }
    pub(super) fn local_image(path: &Path) -> bool {
        use std::os::windows::fs::MetadataExt;
        let root: Vec<u16> = path.as_os_str().encode_wide().take(3).chain([0]).collect();
        if root.len() != 4 || !matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3) {
            return false;
        }
        let mut paths = path.ancestors().collect::<Vec<_>>();
        paths.reverse();
        for part in paths {
            let Ok(meta) = fs::symlink_metadata(part) else {
                return false;
            };
            // Skip reparse points, offline files and cloud placeholders.
            if meta.file_attributes() & (0x400 | 0x1000 | 0x40000 | 0x400000) != 0 {
                return false;
            }
            if part == path && !meta.is_file() {
                return false;
            }
        }
        true
    }
    // Allocate both representations first. Until SetClipboardData succeeds, the
    // memory is ours. Windows owns each successful transfer after that call.
    struct Block {
        handle: H,
        wipe_len: usize,
    }
    impl Block {
        unsafe fn new(bytes: &[u8]) -> ClipResult<Self> {
            let block = Self {
                handle: GlobalAlloc(0x42, bytes.len()),
                wipe_len: 0,
            };
            if block.handle == 0 {
                return Err("Insufficient memory.");
            }
            let ptr = GlobalLock(block.handle);
            if ptr.is_null() {
                return Err("Insufficient memory.");
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
            GlobalUnlock(block.handle);
            Ok(block)
        }
        unsafe fn publish(mut self, format: u32) -> bool {
            if SetClipboardData(format, self.handle) == 0 {
                return false;
            }
            self.handle = 0;
            true
        }
    }
    impl Drop for Block {
        fn drop(&mut self) {
            if self.handle == 0 {
                return;
            }
            unsafe {
                // An unsuccessful private copy still belongs to us.
                if self.wipe_len > 0 {
                    let ptr = GlobalLock(self.handle);
                    if !ptr.is_null() {
                        for i in 0..self.wipe_len {
                            std::ptr::write_volatile(ptr.add(i), 0);
                        }
                        GlobalUnlock(self.handle);
                    }
                }
                GlobalFree(self.handle);
            }
        }
    }
    unsafe fn restore_to_windows(
        h: H,
        path: &Path,
        item: &Entry,
        png_id: u32,
        exclude: u32,
    ) -> ClipResult<u32> {
        let mut formats = Vec::new();
        match item {
            Entry::Text(t) => {
                let raw = Sensitive(text_to_clipboard(t));
                let mut text = Block::new(&raw.0)?;
                text.wipe_len = raw.0.len();
                formats.push((CF_UNICODETEXT, text));
            }
            Entry::Image(pic) => {
                let (png, dib) = restore_picture(path, pic)?;
                formats.push((png_id, Block::new(&png)?));
                formats.push((CF_DIBV5, Block::new(&dib)?));
            }
        };
        let flag = Block::new(&1u32.to_le_bytes())?;
        let open = Open::new(h)?;
        if EmptyClipboard() == 0 {
            return Err(BUSY);
        }
        if !flag.publish(exclude) {
            return Err("Windows could not restore this item.");
        }
        let mut success = false;
        for (fmt, data) in formats {
            success |= data.publish(fmt);
        }
        if !success {
            return Err("Windows could not restore this item.");
        }
        let sequence = GetClipboardSequenceNumber();
        drop(open);
        Ok(sequence)
    }
    include!("clipboard_tray/field.rs");
    include!("clipboard_tray/update_ui.rs");
    struct App {
        updates: UpdateUi,
        tray_gesture: tray::Gesture,
        search: Search,
        field: Field,
        thumbs: RefCell<std::collections::HashMap<i64, RgbaImage>>,
        live: LiveView,
        path: PathBuf,
        items: Vec<Entry>,
        worker: Worker,
        png: u32,
        mime_png: u32,
        selected: usize,
        first: usize,
        dpi: i32,
        icon: H,
        taskbar: u32,
        shortcut: Option<Shortcut>,
        backup: bool,
        paused: bool,
        skip: [u32; 4],
        sequence: u32,
        retries: u8,
        problem: String,
        previous: H,
        colors: Palette,
        settings: bool,
        option: usize,
        revision: u64,
        pressed: Option<Target>,
        startup: SignIn,
        settings_dir: PathBuf,
        storage: Storage,
        watching_sessions: bool,
        modal: bool,
        win_v_wanted: bool,
    }
    thread_local! { static STATE:RefCell<Option<App>>=const{RefCell::new(None)}; }
    fn with_app<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
        STATE.with(|s| s.try_borrow_mut().ok()?.as_mut().map(f))
    }
    impl App {
        fn load(h: H) -> Result<Self, String> {
            let dir =
                PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is missing")?)
                    .join("PrivateClipboard");
            let (archive, warning) = load_for_launch(&dir, open_data, |ms| {
                thread::sleep(std::time::Duration::from_millis(ms))
            });
            let path = archive.path.clone();
            let storage = archive.storage;
            let items = archive.items.clone();
            let worker = Worker::start(archive, move || unsafe {
                PostMessageW(h, WM_READY, 0, 0);
            })
            .map_err(|e| e.to_string())?;
            let (pref, prefs_ok) = launch_preferences(&dir);
            let warning = if prefs_ok {
                warning
            } else {
                "Settings unreadable. Capture paused."
            };
            let png = unsafe { RegisterClipboardFormatW(wide("PNG").as_ptr()) };
            let mime_png = unsafe { RegisterClipboardFormatW(wide("image/png").as_ptr()) };
            if png == 0 {
                return Err("Could not register the PNG clipboard format.".into());
            }
            let skip = [
                "ExcludeClipboardContentFromMonitorProcessing",
                "CanIncludeInClipboardHistory",
                "Clipboard Viewer Ignore",
                "org.nspasteboard.ConcealedType",
            ]
            .map(|s| unsafe { RegisterClipboardFormatW(wide(s).as_ptr()) });
            if skip.contains(&0) {
                return Err("Could not initialize privacy filters.".into());
            }
            Ok(Self {
                search: Search::default(),
                field: Field::default(),
                thumbs: RefCell::default(),
                live: LiveView::default(),
                path,
                items,
                worker,
                png,
                mime_png,
                selected: 0,
                first: 0,
                dpi: unsafe { GetDpiForSystem().max(96) as i32 },
                icon: 0,
                taskbar: unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) },
                shortcut: None,
                backup: false,
                tray_gesture: Default::default(),
                updates: UpdateUi {
                    schedule: pref.updates,
                    ..Default::default()
                },
                paused: pref.paused,
                win_v_wanted: pref.win_v,
                skip,
                sequence: 0,
                retries: 0,
                problem: warning.to_owned(),
                previous: 0,
                colors: unsafe { theme() },
                settings: false,
                option: 0,
                revision: 0,
                pressed: None,
                startup: unsafe { sign_in() },
                settings_dir: dir,
                storage,
                watching_sessions: false,
                modal: false,
            })
        }
        fn save_settings(&mut self) {
            let pref = Preferences {
                paused: self.paused,
                win_v: self.win_v_wanted,
                updates: self.updates.schedule,
            };
            if pref.save(&self.settings_dir).is_err() {
                self.problem = "Setting changed for this session only.".into();
            }
        }
        fn select(&mut self, index: usize) {
            (self.selected, self.first) = selected_range(index, self.first, self.list_len());
        }
        fn submit(&mut self, job: Work) {
            if let Err(e) = self.worker.submit(job) {
                self.problem = e.to_owned();
            }
        }
        fn drain(&mut self) {
            while let Some(update) = self.worker.poll() {
                if self.revision != update.revision {
                    self.revision = update.revision;
                    if let Some(item) = update.newest {
                        add_item(&mut self.items, item);
                    } else {
                        self.items.clear();
                    }
                    self.search.refresh(&self.items);
                    self.pressed = None;
                    if update.cleared {
                        self.thumbs.borrow_mut().clear();
                        self.search.reset();
                    }
                    if let (Some(row), Some(Entry::Text(text))) =
                        (&self.live.row, self.items.first())
                        && text.as_ref() == row.text
                    {
                        self.clear_live();
                    }
                    self.select(0);
                }
                match update.result {
                    Ok(()) => {
                        self.problem.clear();
                        if update.cleared {
                            self.settings = false;
                        }
                    }
                    Err(e) => self.problem = e.to_owned(),
                }
            }
        }
        fn over_search(&self, x: i32, y: i32) -> bool {
            !self.settings
                && !self.modal
                && search::text_area(x * 96 / self.dpi, y * 96 / self.dpi, self.search.active())
        }
        fn hit(&self, l: isize) -> Option<Target> {
            let x = (l as i16 as i32) * 96 / self.dpi;
            let y = ((l >> 16) as i16 as i32) * 96 / self.dpi;
            if resume_at(x, y, self.paused, self.settings) {
                return Some(Target::Resume);
            }
            if !self.settings
                && self.search.active()
                && (348..388).contains(&x)
                && (78..116).contains(&y)
            {
                return Some(Target::ClearSearch);
            }
            match target(
                x,
                y,
                self.settings,
                self.first,
                self.list_len(),
                self.revision,
            )? {
                Target::Entry(i, _) => self.at(i),
                Target::ClearHistory(_) if self.items.is_empty() || self.modal => None,
                other => Some(other),
            }
        }
        unsafe fn capture(&mut self, h: H, new_event: bool) {
            KillTimer(h, 1);
            let sequence = GetClipboardSequenceNumber();
            if self.live.changed(sequence) {
                self.pressed = None;
                self.select(0);
            }
            if self.paused || (sequence != 0 && self.sequence == sequence) {
                return;
            }
            if new_event {
                self.retries = 0;
            }
            let result = Open::new(h).and_then(|open| {
                let result = open.snapshot(self);
                if !matches!(result, Err(BUSY)) {
                    self.sequence = GetClipboardSequenceNumber();
                }
                result
            });
            match result {
                Ok(Some(source)) => self.submit(Work::Add(source)),
                Ok(None) => {}
                Err(BUSY) if self.retries < 6 => {
                    self.retries += 1;
                    SetTimer(h, 1, 40 * self.retries as u32, 0);
                }
                Err(err) => self.problem = err.to_owned(),
            }
        }
        unsafe fn restore(&mut self, h: H, index: usize) -> bool {
            let Some(item) = self.items.get(index) else {
                return false;
            };
            match restore_to_windows(h, &self.path, item, self.png, self.skip[0]) {
                Ok(sequence) => {
                    self.sequence = sequence;
                    self.problem.clear();
                    true
                }
                Err(e) => {
                    self.problem = e.to_owned();
                    false
                }
            }
        }
    }

    unsafe fn list_focused(h: H) -> bool {
        GetForegroundWindow() == h && IsWindowVisible(h) != 0
    }
    impl App {
        fn list_len(&self) -> usize {
            self.search.len(&self.live, self.items.len())
        }
        fn at(&self, i: usize) -> Option<Target> {
            self.search
                .at(&self.live, self.items.len(), i, self.revision)
        }
        fn clear_search(&mut self) {
            self.search.reset();
            self.field.editing = false;
            self.pressed = None;
            self.select(0);
        }
        fn clear_live(&mut self) {
            self.live.reset();
            self.pressed = None;
            self.select(0);
        }
        // The listener calls snapshot only. A current-text preview is requested
        // separately from the visible list and is bounded to the original copy.
        unsafe fn inspect_current(&mut self, h: H) {
            KillTimer(h, 6);
            if self.modal || self.settings || self.paused || IsWindowVisible(h) == 0 {
                self.live.pending = None;
                return;
            }
            let seq = GetClipboardSequenceNumber();
            let focused = list_focused(h);
            let ready = self.live.may_read(seq, focused);
            if self.live.pending.is_none() {
                return;
            }
            let result = if !ready {
                Err(BUSY)
            } else {
                Open::new(h).and_then(|clip| {
                    if !list_focused(h)
                        || seq != GetClipboardSequenceNumber()
                        || GetClipboardOwner() == h
                    {
                        return Ok(None);
                    }
                    if !clip.has(CF_UNICODETEXT) || !clip.excluded(self.skip)? {
                        return Ok(None);
                    }
                    // Delayed rendering may assign a new sequence while this
                    // clipboard lock is held. Check it again after releasing.
                    let text = clip.paste_text()?;
                    let rendered = GetClipboardSequenceNumber();
                    if rendered == 0 {
                        return Ok(None);
                    }
                    Ok(Some((text, rendered)))
                })
            };
            match result {
                Ok(Some((text, rendered))) => {
                    self.live.pending = Some((rendered, 0));
                    self.live.present(
                        GetClipboardSequenceNumber(),
                        list_focused(h),
                        text,
                        &self.items,
                    );
                    if self.live.row.is_some() {
                        self.pressed = None;
                        self.problem.clear();
                        self.select(0);
                    }
                }
                Ok(None) => self.live.pending = None,
                Err(BUSY) => {
                    if let Some(delay) = self.live.retry()
                        && SetTimer(h, 6, delay, 0) != 0
                    {
                        return;
                    }
                    self.live.pending = None;
                    self.problem = "Click the list, then press Ctrl + V to add text.".into();
                }
                Err(message) => {
                    self.live.pending = None;
                    self.problem = message.into();
                }
            }
        }
        unsafe fn use_current(&mut self, h: H, id: u32) -> bool {
            if self.settings || self.modal || self.paused {
                return false;
            }
            let Some(text) = self
                .live
                .selection(id, GetClipboardSequenceNumber(), list_focused(h))
            else {
                self.clear_live();
                self.problem = "Clipboard changed. Copy again and reopen.".into();
                return false;
            };
            // It is already on the clipboard. Leave the original formats and
            // ownership alone, then save as an ordinary, unpinned text entry.
            if let Err(msg) = self.worker.submit(Work::Add(Snapshot::Text(text))) {
                self.problem = msg.to_owned();
                return false;
            }
            self.clear_live();
            self.problem.clear();
            true
        }
    }
    unsafe fn request_current(h: H) {
        with_app(|a| {
            if a.settings || a.modal || a.paused {
                return;
            }
            a.live.request(GetClipboardSequenceNumber());
            a.inspect_current(h);
        });
        redraw(h);
    }
    unsafe fn open_list(h: H) {
        show(h, false);
        request_current(h);
    }
    // The tray icon is generated locally. CreateIcon accepts bottom-up BGRA rows.
    unsafe fn clipboard_icon(instance: H, p: Palette) -> H {
        let mut alpha = [0xffu8; 128];
        let mut rgba = [0u32; 1024];
        for y in 0..32usize {
            for x in 0..32usize {
                let color = icon::pixel(x, y, p.icon, p.icon_ink);
                if color != 0 {
                    alpha[(31 - y) * 4 + x / 8] &= !(0x80u8 >> (x % 8));
                    rgba[(31 - y) * 32 + x] = color;
                }
            }
        }
        CreateIcon(
            instance,
            32,
            32,
            1,
            32,
            alpha.as_ptr(),
            rgba.as_ptr().cast(),
        )
    }
    unsafe fn notify(h: H, op: u32) -> bool {
        let Some(icon) = with_app(|a| a.icon) else {
            return false;
        };
        let mut n: Tray = zeroed();
        n.size = size_of::<Tray>() as u32;
        n.hwnd = h;
        n.id = 1;
        n.flags = 7;
        n.icon = icon;
        n.callback = TRAY_MSG;
        n.tip = tray_tooltip();
        Shell_NotifyIconW(op, &n) != 0
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn RoundRect(dc: H, l: i32, t: i32, r: i32, b: i32, cx: i32, cy: i32) -> i32;
        fn GetStockObject(id: i32) -> H;
    }
    struct Canvas {
        dc: H,
        dpi: i32,
    }
    impl Canvas {
        fn rect(&self, x: i32, y: i32, w: i32, h: i32) -> Rect {
            let s = |v| scale(v, self.dpi);
            Rect {
                l: s(x),
                t: s(y),
                r: s(x + w),
                b: s(y + h),
            }
        }
        unsafe fn fill(&self, x: i32, y: i32, w: i32, h: i32, c: u32) {
            let b = CreateSolidBrush(rgb(c));
            FillRect(self.dc, &self.rect(x, y, w, h), b);
            DeleteObject(b);
        }
        unsafe fn rounded(&self, x: i32, y: i32, w: i32, h: i32, r: i32, c: u32) {
            let b = CreateSolidBrush(rgb(c));
            let old = SelectObject(self.dc, b);
            let pen = SelectObject(self.dc, GetStockObject(8));
            let area = self.rect(x, y, w, h);
            let d = scale(r * 2, self.dpi);
            RoundRect(self.dc, area.l, area.t, area.r + 1, area.b + 1, d, d);
            SelectObject(self.dc, pen);
            SelectObject(self.dc, old);
            DeleteObject(b);
        }
        #[allow(clippy::too_many_arguments)]
        unsafe fn label(
            &self,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            value: &str,
            sz: i32,
            weight: i32,
            color: u32,
        ) {
            let f = CreateFontW(
                -scale(sz, self.dpi),
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                wide("Segoe UI").as_ptr(),
            );
            let old = SelectObject(self.dc, f);
            SetTextColor(self.dc, rgb(color));
            let mut r = self.rect(x, y, w, h);
            DrawTextW(self.dc, wide(value).as_ptr(), -1, &mut r, 0x8824);
            SelectObject(self.dc, old);
            DeleteObject(f);
        }
        unsafe fn card(&self, y: i32, height: i32, selected: bool, p: Palette) -> (u32, u32) {
            let (bg, fg, mark) = if selected {
                (p.pick, p.pick_ink, p.pick_accent)
            } else {
                (p.card, p.ink, p.muted)
            };
            self.rounded(
                14,
                y,
                WIDTH - 28,
                height,
                8,
                if selected { mark } else { p.edge },
            );
            self.rounded(15, y + 1, WIDTH - 30, height - 2, 7, bg);
            if selected {
                self.rounded(15, y + (height - 24) / 2, 4, 24, 2, mark);
            }
            (fg, mark)
        }
        unsafe fn draw(&self, a: &App, focused: bool) {
            let p = a.colors;
            self.fill(0, 0, WIDTH, HEIGHT, p.edge);
            self.fill(1, 1, WIDTH - 2, HEIGHT - 2, p.bg);
            let title = if a.settings { "Settings" } else { NAME };
            if a.paused && !a.settings {
                self.label(17, 10, 161, 35, title, 18, 600, p.ink);
            } else {
                self.label(20, 10, 278, 35, title, 21, 600, p.ink);
            }
            if a.settings {
                self.label(305, 9, 45, 36, "Back", 15, 600, p.accent);
            } else {
                if a.paused {
                    self.rounded(180, 10, 117, 33, 7, p.pick);
                    self.label(188, 10, 106, 33, "Resume capture", 13, 600, p.pick_accent);
                }
                for x in [318, 326, 334] {
                    self.rounded(x, 26, 4, 4, 2, p.ink);
                }
            }
            self.label(366, 6, 30, 40, "×", 23, 400, p.ink);
            let hint = if a.settings {
                let mode = if p.high {
                    "High contrast"
                } else if p.dark {
                    "Dark mode"
                } else {
                    "Light mode"
                };
                let status = if a.updates.status.is_empty() {
                    mode
                } else {
                    a.updates.status
                };
                format!("Version {}   ·   {status}", updates::INSTALLED)
            } else {
                let info = if a.paused {
                    "Paused"
                } else {
                    match a.storage {
                        Storage::Primary => "Encrypted locally",
                        Storage::Recovery => "Recovery history",
                        Storage::Memory => "Session text only",
                    }
                };
                if a.search.active() {
                    format!("{} of {} saved", a.list_len(), a.items.len())
                } else {
                    format!("{info}   ·   {}", a.items.len())
                }
            };
            self.label(
                21,
                48,
                if a.settings { 365 } else { 232 },
                26,
                &hint,
                14,
                400,
                p.muted,
            );
            if !a.settings {
                let (x, y, w, h) = CLEAR_BUTTON;
                let enabled = !a.items.is_empty();
                let highlight =
                    enabled && (p.high || matches!(a.pressed, Some(Target::ClearHistory(_))));
                self.rounded(x, y, w, h, 6, if highlight { p.pick } else { p.edge });
                let ink = if !enabled {
                    p.muted
                } else if highlight {
                    p.pick_ink
                } else {
                    p.ink
                };
                self.label(x + 16, y, w - 18, h, "Clear history", 14, 600, ink);
            }
            if a.settings {
                let check_label = a.updates.label();
                let list: [(&str, &str); SETTINGS] = [
                    (
                        if a.paused {
                            "Resume capture"
                        } else {
                            "Pause capture"
                        },
                        "",
                    ),
                    (
                        "Use Win + V",
                        if a.shortcut.is_some() {
                            "On"
                        } else if a.win_v_wanted {
                            "Retry"
                        } else {
                            "Off"
                        },
                    ),
                    ("Start at sign-in", a.startup.label()),
                    ("Windows clipboard settings", "Open"),
                    (
                        &check_label,
                        if a.updates.job.is_some() {
                            ""
                        } else if a.updates.available.is_some() {
                            "View"
                        } else {
                            "GitHub"
                        },
                    ),
                    (
                        "Daily update notifications",
                        if a.updates.schedule.daily {
                            "On"
                        } else {
                            "Off"
                        },
                    ),
                    ("Quit Private Clipboard", ""),
                ];
                for (i, (name, value)) in list.iter().enumerate() {
                    let y = OPTION_TOP + i as i32 * OPTION_STEP;
                    let (fg, mark) = self.card(y, 56, i == a.option, p);
                    self.label(31, y, 276, 56, name, 15, 500, fg);
                    self.label(326, y, 57, 56, value, 14, 600, mark);
                }
            } else {
                self.rounded(
                    14,
                    78,
                    WIDTH - 28,
                    38,
                    8,
                    if focused { p.ink } else { p.edge },
                );
                let inset = if focused { 2 } else { 1 };
                self.rounded(
                    14 + inset,
                    78 + inset,
                    WIDTH - 28 - 2 * inset,
                    38 - 2 * inset,
                    8 - inset,
                    p.card,
                );
                if a.search.active() {
                    self.label(360, 78, 26, 38, "×", 20, 500, p.ink);
                }
                if a.list_len() == 0 {
                    self.label(
                        30,
                        172,
                        340,
                        32,
                        if a.search.active() {
                            "No matching text"
                        } else {
                            "No history yet"
                        },
                        19,
                        600,
                        p.ink,
                    );
                    let hint = if a.search.active() {
                        "Try another keyword or press Esc."
                    } else if a.paused {
                        "Choose Resume capture above."
                    } else {
                        "Copy text or an image to see it here."
                    };
                    self.label(30, 207, 340, 32, hint, 15, 400, p.muted);
                }
                for row in 0..ROWS {
                    let y = FIRST + STEP * row as i32;
                    let i = a.first + row;
                    if i >= a.list_len() {
                        break;
                    }
                    let picked = i == a.selected;
                    let (fg, mark) = self.card(y, CARD, picked, p);
                    if !a.search.active()
                        && i == 0
                        && let Some(current) = &a.live.row
                    {
                        self.label(25, y, 32, CARD, "Now", 13, 600, mark);
                        self.text_preview(y, &display_text(&current.text), fg);
                        continue;
                    }
                    let Some(Target::Entry(number, _)) = a.at(i) else {
                        continue;
                    };
                    let item = &a.items[number];
                    self.label(
                        26,
                        y,
                        28,
                        CARD,
                        &if number < 999 {
                            format!("{:02}", number + 1)
                        } else {
                            "•".into()
                        },
                        13,
                        600,
                        mark,
                    );
                    match item {
                        Entry::Text(s) => self.text_preview(y, &a.search.preview(s), fg),
                        Entry::Image(pic) => {
                            let bg = if picked { p.pick } else { p.card };
                            let mut thumbs = a.thumbs.borrow_mut();
                            if thumbs.len() >= 16 && !thumbs.contains_key(&pic.id) {
                                thumbs.clear();
                            }
                            if let std::collections::hash_map::Entry::Vacant(slot) =
                                thumbs.entry(pic.id)
                                && let Ok(img) = pic.thumbnail(&a.path)
                            {
                                slot.insert(img);
                            }
                            if let Some(thumb) = thumbs.get(&pic.id) {
                                self.thumbnail(y, pic, thumb, bg);
                            }
                            self.label(225, y + 13, 149, 30, "Image", 16, 600, fg);
                            let dims = format!("{} × {}", pic.w, pic.h);
                            self.label(225, y + 44, 149, 24, &dims, 14, 400, mark);
                        }
                    }
                }
                if a.list_len() > ROWS {
                    let length = (370 * ROWS / a.list_len()).max(12);
                    let top = (370 - length) * a.first / (a.list_len() - ROWS);
                    self.rounded(WIDTH - 9, FIRST + top as i32, 3, length as i32, 1, p.muted);
                }
            }
            self.fill(16, HEIGHT - 48, WIDTH - 32, 1, p.edge);
            let hint = if a.search.active() {
                "Enter to copy    ·    Esc to clear search"
            } else if a.field.editing && !a.settings {
                "Ctrl + V to paste into search"
            } else if a.live.pending.is_some() {
                "Checking current clipboard…"
            } else if a.live.row.is_some() && a.selected == 0 {
                "Click or Enter to save this text to history"
            } else if a.worker.pending > 0 {
                "Saving history…"
            } else if a.settings {
                "Enter to select    ·    Esc to go back"
            } else {
                "Click or Enter to copy   ·   Ctrl + V to add text"
            };
            if a.problem.is_empty() {
                self.label(21, HEIGHT - 42, 365, 34, hint, 14, 400, p.muted);
            } else {
                self.label(21, HEIGHT - 42, 365, 34, &a.problem, 13, 600, p.accent);
            }
        }
    }
    #[repr(C)]
    struct BitmapInfo {
        size: u32,
        w: i32,
        h: i32,
        planes: u16,
        bits: u16,
        compression: u32,
        bytes: u32,
        xppm: i32,
        yppm: i32,
        used: u32,
        important: u32,
    }
    const _: () = assert!(size_of::<BitmapInfo>() == 40);
    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn GetTextExtentExPointW(
            dc: H,
            text: *const u16,
            len: i32,
            max: i32,
            count: *mut i32,
            dx: *mut i32,
            size: *mut Point,
        ) -> i32;
        fn StretchDIBits(
            dc: H,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            sx: i32,
            sy: i32,
            sw: i32,
            sh: i32,
            pixels: *const u8,
            info: *const BitmapInfo,
            usage: u32,
            op: u32,
        ) -> i32;
        fn SetStretchBltMode(dc: H, mode: i32) -> i32;
        fn SetBrushOrgEx(dc: H, x: i32, y: i32, old: *mut Point) -> i32;
    }
    impl Canvas {
        unsafe fn thumbnail(&self, y: i32, pic: &Picture, thumb: &RgbaImage, bg: u32) {
            let (w, h) = fit(pic.w, pic.h, 156, 74);
            let (x, y) = (56 + (156 - w as i32) / 2, y + (CARD - h as i32) / 2);
            let area = self.rect(x, y, w as i32, h as i32);
            let bgr = preview_bgr(thumb, bg);
            let info = BitmapInfo {
                size: 40,
                w: thumb.width() as i32,
                h: -(thumb.height() as i32),
                planes: 1,
                bits: 32,
                compression: 0,
                bytes: bgr.len() as u32,
                xppm: 0,
                yppm: 0,
                used: 0,
                important: 0,
            };
            let old = SetStretchBltMode(self.dc, 4);
            SetBrushOrgEx(self.dc, 0, 0, std::ptr::null_mut());
            StretchDIBits(
                self.dc,
                area.l,
                area.t,
                (area.r - area.l).max(1),
                (area.b - area.t).max(1),
                0,
                0,
                info.w,
                -info.h,
                bgr.as_ptr(),
                &info,
                0,
                0xcc0020,
            );
            if old != 0 {
                SetStretchBltMode(self.dc, old);
            }
        }
        // Measure actual rendered width. Use DT_NOPREFIX so "&" is literal,
        // and avoid making a second UTF-16 buffer just for the on-screen text.
        unsafe fn fit_line(&self, s: &[u16], color: u32, area: Rect) -> bool {
            let dc = self.dc;
            SetTextColor(dc, rgb(color));
            for sz in [16, 15, 14, 13, 12, 11, 10] {
                let font = CreateFontW(
                    -scale(sz, self.dpi),
                    0,
                    0,
                    0,
                    400,
                    0,
                    0,
                    0,
                    1,
                    0,
                    0,
                    5,
                    0,
                    wide("Segoe UI").as_ptr(),
                );
                if font == 0 {
                    continue;
                }
                let old = SelectObject(dc, font);
                let mut rows = Vec::new();
                let mut cursor = 0;
                let mut top = area.t;
                while cursor < s.len() {
                    let part = &s[cursor..];
                    let mut fit = 0;
                    let mut extent = Point::default();
                    if GetTextExtentExPointW(
                        dc,
                        part.as_ptr(),
                        part.len() as i32,
                        area.r - area.l - 2,
                        &mut fit,
                        std::ptr::null_mut(),
                        &mut extent,
                    ) == 0
                        || fit <= 0
                    {
                        break;
                    }
                    let count = line_break(part, fit as usize);
                    let bottom = top + extent.y + 1;
                    if count == 0 || bottom > area.b {
                        break;
                    }
                    rows.push((cursor, count, top, bottom));
                    cursor += count;
                    top = bottom;
                }
                if cursor == s.len() {
                    let shift = (area.b - top) / 2;
                    for (start, count, top, bottom) in rows {
                        let mut r = Rect {
                            l: area.l,
                            t: top + shift,
                            r: area.r,
                            b: bottom + shift,
                        };
                        DrawTextW(dc, s[start..].as_ptr(), count as i32, &mut r, 0x820);
                    }
                }
                SelectObject(dc, old);
                DeleteObject(font);
                if cursor == s.len() {
                    return true;
                }
            }
            false
        }
        unsafe fn text_preview(&self, y: i32, text: &str, fg: u32) {
            let mut content = wide(text);
            let mut area = self.rect(59, y + 10, 309, CARD - 20);
            if content.len() <= 129
                && !text.contains(['\n', '\r'])
                && self.fit_line(&content[..content.len() - 1], fg, area)
            {
                wipe(&mut content);
                return;
            }
            let f = CreateFontW(
                -scale(16, self.dpi),
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                wide("Segoe UI").as_ptr(),
            );
            let old = SelectObject(self.dc, f);
            let mut measure = area;
            let style = 0x800 | 0x10 | 0x2000;
            SetTextColor(self.dc, rgb(fg));
            DrawTextW(self.dc, content.as_ptr(), -1, &mut measure, style | 0x400);
            let space = area.b - area.t - (measure.b - measure.t);
            if space > 0 {
                area.t += space / 2;
            }
            DrawTextW(self.dc, content.as_ptr(), -1, &mut area, style | 0x8000);
            SelectObject(self.dc, old);
            DeleteObject(f);
            wipe(&mut content);
        }
    }
    unsafe fn paint(h: H) {
        let mut p: Paint = zeroed();
        let dest = BeginPaint(h, &mut p);
        if dest != 0 {
            with_app(|a| {
                let w = scale(WIDTH, a.dpi);
                let height = scale(HEIGHT, a.dpi);
                let focused =
                    !a.settings && !a.modal && GetFocus() == a.field.hwnd && list_focused(h);
                let dc = CreateCompatibleDC(dest);
                let bitmap = CreateCompatibleBitmap(dest, w, height);
                if dc != 0 && bitmap != 0 {
                    let old = SelectObject(dc, bitmap);
                    SetBkMode(dc, 1);
                    Canvas { dc, dpi: a.dpi }.draw(a, focused);
                    BitBlt(dest, 0, 0, w, height, dc, 0, 0, 0x00cc0020);
                    SelectObject(dc, old);
                } else {
                    SetBkMode(dest, 1);
                    Canvas {
                        dc: dest,
                        dpi: a.dpi,
                    }
                    .draw(a, focused);
                }
                if bitmap != 0 {
                    DeleteObject(bitmap);
                }
                if dc != 0 {
                    DeleteDC(dc);
                }
            });
        }
        EndPaint(h, &p);
    }
    unsafe fn redraw(h: H) {
        sync_field(h);
        InvalidateRect(h, null(), 0);
    }
    unsafe fn place(h: H) {
        let mut pt = Point::default();
        GetCursorPos(&mut pt);
        let mon = MonitorFromPoint(pt, 2);
        let mut monitor: Monitor = zeroed();
        monitor.size = size_of::<Monitor>() as u32;
        let (mut dx, mut dy) = (0u32, 0u32);
        let mut dpi = if GetDpiForMonitor(mon, 0, &mut dx, &mut dy) == 0 {
            dx as i32
        } else {
            GetDpiForSystem() as i32
        };
        dpi = dpi.clamp(96, 768);
        let work = if GetMonitorInfoW(mon, &mut monitor) != 0 {
            monitor.work
        } else {
            Rect {
                l: 0,
                t: 0,
                r: scale(WIDTH, dpi) + 30,
                b: scale(HEIGHT, dpi) + 30,
            }
        };
        let (aw, ah) = (work.r - work.l, work.b - work.t);
        dpi = dpi.min(aw * 96 / WIDTH).min(ah * 96 / HEIGHT).max(48);
        with_app(|a| a.dpi = dpi);
        layout_field(dpi);
        let w = scale(WIDTH, dpi);
        let ht = scale(HEIGHT, dpi);
        let x = (work.r - w - scale(12, dpi)).max(work.l);
        let y = (work.b - ht - scale(12, dpi)).max(work.t);
        SetWindowPos(h, -1, x, y, w, ht, 0x0010);
    }
    unsafe fn show(h: H, settings: bool) {
        KillTimer(h, BLUR_TRAY);
        with_app(|a| a.tray_gesture.leave_shell());
        KillTimer(h, 6);
        let fg = GetForegroundWindow();
        with_app(|a| a.drain());
        let startup = sign_in();
        if with_app(|a| {
            if a.modal {
                return false;
            }
            if fg != 0 && fg != h {
                a.previous = fg;
            }
            a.clear_search();
            a.clear_live();
            a.settings = settings;
            a.option = 0;
            a.pressed = None;
            a.startup = startup;
            a.select(0);
            true
        }) != Some(true)
        {
            return;
        }
        refresh_theme(h);
        place(h);
        ShowWindow(h, 5);
        SetForegroundWindow(h);
        redraw(h);
    }
    unsafe fn hide(h: H, back: bool) {
        KillTimer(h, BLUR_TRAY);
        with_app(|a| a.tray_gesture.leave_shell());
        KillTimer(h, 6);
        let target = with_app(|a| {
            a.clear_search();
            a.clear_live();
            a.previous
        })
        .unwrap_or_default();
        sync_field_text();
        if let Some(edit) = with_app(|a| a.field.hwnd) {
            SendMessageW(edit, 0xcd, 0, 0);
        } // EM_EMPTYUNDOBUFFER
        ShowWindow(h, 0);
        redraw(h);
        if back && target != 0 && target != h && IsWindowVisible(target) != 0 {
            SetForegroundWindow(target);
        }
    }
    unsafe fn set_screen(h: H, settings: bool) {
        KillTimer(h, 6);
        let startup = sign_in();
        with_app(|a| {
            a.clear_search();
            a.clear_live();
            a.settings = settings;
            a.option = 0;
            a.pressed = None;
            a.startup = startup;
        });
        redraw(h);
    }
    unsafe fn option(h: H, i: usize) {
        with_app(|a| {
            a.option = i;
            a.problem.clear();
        });
        match i {
            0 => {
                KillTimer(h, 1);
                let seq = GetClipboardSequenceNumber();
                with_app(|a| {
                    a.paused = !a.paused;
                    a.sequence = seq;
                    a.save_settings();
                });
                notify(h, 1);
            }
            1 => {
                with_app(|a| {
                    a.win_v_wanted = !a.win_v_wanted;
                    a.save_settings();
                });
                restore_bindings(h, false);
                notify(h, 1);
            }
            2 => {
                let result = set_startup(sign_in() != SignIn::Here);
                let on = sign_in();
                with_app(|a| {
                    a.startup = on;
                    if let Err(msg) = result {
                        a.problem = msg;
                    }
                });
            }
            3 => {
                if ShellExecuteW(
                    h,
                    null(),
                    wide("ms-settings:clipboard").as_ptr(),
                    null(),
                    null(),
                    1,
                ) <= 32
                {
                    with_app(|a| a.problem = "Open Settings > System > Clipboard.".into());
                } else {
                    hide(h, false);
                }
            }
            4 => {
                if let Some(v) =
                    with_app(|a| a.updates.available.filter(|_| a.updates.job.is_none())).flatten()
                {
                    view_update(h, v);
                } else {
                    check_updates(h, true);
                }
            }
            5 => toggle_daily(h),
            6 => {
                DestroyWindow(h);
                return;
            }
            _ => {}
        }
        redraw(h);
    }
    unsafe fn confirm_clear(h: H, revision: u64) {
        if with_app(|a| {
            if a.modal || a.settings || a.items.is_empty() || a.revision != revision {
                return false;
            }
            a.modal = true;
            true
        }) != Some(true)
        {
            return;
        }
        // MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 (No).
        let answer = MessageBoxW(h,wide("Clear all saved text and images, including items hidden by search?\n\nThis cannot be undone. Your current Windows clipboard will stay unchanged.").as_ptr(),wide(NAME).as_ptr(),0x124);
        with_app(|a| {
            a.modal = false;
            if answer == 6 {
                if a.revision == revision {
                    a.submit(Work::Clear(revision));
                } else {
                    a.problem = "New item arrived. Confirm again to clear.".into();
                }
            }
        });
        SetForegroundWindow(h);
        redraw(h);
    }
    unsafe fn activate(h: H, t: Target) {
        match t {
            Target::ClearHistory(revision) => confirm_clear(h, revision),
            Target::ClearSearch => {
                with_app(|a| a.clear_search());
                redraw(h);
            }
            Target::Close => hide(h, true),
            Target::Resume => {
                if with_app(|a| a.paused && !a.settings) == Some(true) {
                    option(h, 0);
                    request_current(h);
                }
            }
            Target::Current(seq) => {
                if with_app(|a| a.use_current(h, seq)) == Some(true) {
                    hide(h, true)
                } else {
                    redraw(h)
                }
            }
            Target::More => set_screen(h, with_app(|a| !a.settings).unwrap_or(false)),
            Target::Option(i) => option(h, i),
            Target::Entry(i, rev) => {
                if with_app(|a| rev == a.revision && a.restore(h, i)) == Some(true) {
                    hide(h, true)
                } else {
                    redraw(h)
                }
            }
        }
    }
    unsafe fn navigate(h: H, key: usize, l: isize) {
        // Paste only in the visible, focused list. Ctrl+V in other applications
        // goes to those applications exactly as it did before.
        if key == V_KEY as usize && GetKeyState(0x11) < 0 && GetKeyState(0x12) >= 0 {
            if l & (1 << 30) != 0 || GetForegroundWindow() != h || IsWindowVisible(h) == 0 {
                return;
            }
            with_app(|a| {
                if a.modal || a.settings {
                    return;
                }
                if let Some(row) = &a.live.row {
                    let id = row.sequence;
                    a.use_current(h, id);
                    return;
                }
                let text = Open::new(h).and_then(|c| c.paste_text());
                if GetForegroundWindow() != h || IsWindowVisible(h) == 0 {
                    return;
                }
                match text {
                    Ok(value) => {
                        a.pressed = None;
                        a.select(0);
                        a.submit(Work::Add(Snapshot::Text(value)));
                    }
                    Err(e) => a.problem = e.into(),
                }
            });
            redraw(h);
            return;
        }
        if key == 27 && with_app(|a| !a.settings && a.search.active()) == Some(true) {
            activate(h, Target::ClearSearch);
            return;
        }
        if key == 27 {
            if with_app(|a| a.settings) == Some(true) {
                set_screen(h, false);
            } else {
                hide(h, true);
            }
            return;
        }
        if key == 13 || key == 0x79 {
            if l & (1 << 30) != 0 {
                return;
            }
            if key == 0x79 {
                activate(h, Target::More);
                return;
            }
            if with_app(|a| !a.search.active() && a.live.pending.is_some()) == Some(true) {
                return;
            }
            if let Some(t) = with_app(|a| {
                if a.settings {
                    Some(Target::Option(a.option))
                } else {
                    a.at(a.selected)
                }
            })
            .flatten()
            {
                activate(h, t);
            }
            return;
        }
        with_app(|a| {
            if a.settings {
                a.option = navigate_index(key, a.option, SETTINGS);
            } else {
                a.select(navigate_index(key, a.selected, a.list_len()));
            }
        });
        redraw(h);
    }
    unsafe fn window_class(h: H) -> String {
        let mut buf = [0u16; 96];
        let n = GetClassNameW(h, buf.as_mut_ptr(), buf.len() as i32);
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }

    // The overflow flyout can take focus long before an icon callback.
    // Track this only while the shell is actually handling the interaction.
    unsafe fn in_tray(h: H) -> bool {
        let fg = GetForegroundWindow();
        let class = window_class(fg);
        match class.as_str() {
            "TopLevelWindowForOverflowXamlIsland" | "NotifyIconOverflowWindow" => return true,
            "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" => {
                for name in [
                    "TopLevelWindowForOverflowXamlIsland",
                    "NotifyIconOverflowWindow",
                ] {
                    let flyout = FindWindowW(wide(name).as_ptr(), null());
                    if flyout != 0 && IsWindowVisible(flyout) != 0 {
                        return true;
                    }
                }
            }
            _ if fg != 0 => return false,
            _ => {}
        }
        let mut pt = Point::default();
        if GetCursorPos(&mut pt) == 0 {
            return false;
        }
        let id = TrayId {
            size: size_of::<TrayId>() as u32,
            hwnd: h,
            id: 1,
            guid: [0; 4],
        };
        let mut rect = Rect::default();
        if Shell_NotifyIconGetRect(&id, &mut rect) == 0 && rect.r > rect.l && rect.b > rect.t {
            return (rect.l..rect.r).contains(&pt.x) && (rect.t..rect.b).contains(&pt.y);
        }
        // Some shells don't expose icon bounds. Only fall back to the
        // foreground taskbar while the pointer is over it.
        fg != 0 && GetAncestor(WindowFromPoint(pt), 2) == fg
    }

    unsafe fn dismiss_if_inactive(h: H, first: bool) {
        if GetForegroundWindow() == h
            || IsWindowVisible(h) == 0
            || with_app(|a| a.modal) != Some(false)
        {
            return;
        }
        if first && SetTimer(h, BLUR_TRAY, 150, 0) != 0 {
            return;
        }
        let shell = in_tray(h);
        hide(h, false);
        if shell && SetTimer(h, BLUR_TRAY, 150, 0) != 0 {
            with_app(|a| a.tray_gesture.shell_dismissed());
        }
    }

    // Win32 can dispatch shell callbacks inside paint, clipboard reads or
    // ShowWindow. Never discard a press because App is already borrowed.
    const TRAY_WAKE: u32 = 0x8008;
    // Paired with installer/close-app.c. A regular WM_CLOSE still hides the panel.
    const SETUP_QUIT: u32 = 0x8009;
    const SETUP_PROPERTY: &str = "PrivateClipboard.SetupQuit";
    thread_local! {
        static TRAY_INPUT:RefCell<std::collections::VecDeque<isize>>=const{RefCell::new(std::collections::VecDeque::new())};
        static HANDLING_TRAY:Cell<bool>=const{Cell::new(false)};
    }
    unsafe fn receive_tray(h: H, l: isize) {
        if !matches!(
            l,
            0x0201 | 0x0203 | tray::BUTTON_UP | tray::KEY_SELECT | 0x0405 | 0x0205 | 0x007b
        ) {
            return;
        }
        if with_app(|a| a.modal) == Some(true) {
            return;
        }
        let first = TRAY_INPUT.with_borrow_mut(|q| {
            q.push_back(l);
            q.len() == 1
        });
        if HANDLING_TRAY.get() {
            return;
        }
        if with_app(|_| ()).is_some() {
            drain_tray(h);
        } else if first {
            // Wake GetMessage even when this was a synchronous shell call.
            PostMessageW(h, TRAY_WAKE, 0, 0);
        }
    }
    unsafe fn drain_tray(h: H) {
        if TRAY_INPUT.with_borrow(|q| q.is_empty()) || HANDLING_TRAY.replace(true) {
            return;
        }
        while let Some(event) = TRAY_INPUT.with_borrow_mut(|q| q.pop_front()) {
            handle_tray(h, event);
        }
        HANDLING_TRAY.set(false);
    }
    unsafe fn handle_tray(h: H, l: isize) {
        match l {
            0x0201 | 0x0203 => {
                let visible = IsWindowVisible(h) != 0;
                with_app(|a| a.tray_gesture.down(visible && !a.modal));
            }
            tray::BUTTON_UP | tray::KEY_SELECT => tray_toggle(h, l),
            0x0405 => {
                if let Some(v) = with_app(|a| {
                    a.updates
                        .available
                        .filter(|_| a.updates.schedule.daily && !a.modal)
                })
                .flatten()
                {
                    view_update(h, v);
                }
            }
            0x0205 | 0x007b => show(h, true),
            _ => {}
        }
    }
    #[test]
    fn reentrant_tray_callbacks_survive_busy_app_in_order() {
        STATE.with_borrow_mut(|_| unsafe {
            receive_tray(0, 0x0201);
            receive_tray(0, tray::BUTTON_UP);
            receive_tray(0, tray::SELECT);
            receive_tray(0, 0x0203);
            receive_tray(0, tray::BUTTON_UP);
        });
        TRAY_INPUT.with_borrow_mut(|q| {
            assert_eq!(
                q.drain(..).collect::<Vec<_>>(),
                [0x201, 0x202, 0x203, 0x202]
            )
        });
    }
    unsafe fn tray_toggle(h: H, message: isize) {
        let visible = IsWindowVisible(h) != 0;
        let action = with_app(|a| {
            if a.modal {
                tray::Action::Ignore
            } else {
                a.tray_gesture.activate(visible, message)
            }
        });
        match action {
            Some(tray::Action::Hide) => hide(h, false),
            Some(tray::Action::Open) => open_list(h),
            _ => {}
        }
    }
    unsafe fn toggle(h: H) {
        if with_app(|a| a.modal) != Some(false) {
            return;
        }
        if IsWindowVisible(h) != 0 && GetForegroundWindow() == h {
            hide(h, true);
        } else {
            open_list(h);
        }
    }

    // Windows DPAPI in current-user scope. Never ask for machine-wide access.
    #[repr(C)]
    struct Blob {
        len: u32,
        data: *mut u8,
    }
    #[link(name = "crypt32")]
    unsafe extern "system" {
        fn CryptProtectData(
            input: *mut Blob,
            label: *const u16,
            entropy: *mut Blob,
            reserved: *mut std::ffi::c_void,
            prompt: *mut std::ffi::c_void,
            flags: u32,
            output: *mut Blob,
        ) -> i32;
        fn CryptUnprotectData(
            input: *mut Blob,
            label: *mut *mut u16,
            entropy: *mut Blob,
            reserved: *mut std::ffi::c_void,
            prompt: *mut std::ffi::c_void,
            flags: u32,
            output: *mut Blob,
        ) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LocalFree(pointer: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
    }
    fn dpapi(bytes: &mut [u8], protect: bool) -> ClipResult<Sensitive> {
        use std::ptr::null_mut;
        const UI_FORBIDDEN: u32 = 1;
        let err = if protect {
            "Could not encrypt clipboard history."
        } else {
            "Could not read protected clipboard history."
        };
        if bytes.is_empty() || bytes.len() > MAX_INDEX {
            return Err(err);
        }
        let mut input = Blob {
            len: bytes.len() as u32,
            data: bytes.as_mut_ptr(),
        };
        let mut output = Blob {
            len: 0,
            data: null_mut(),
        };
        unsafe {
            let result = if protect {
                CryptProtectData(
                    &mut input,
                    null(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    UI_FORBIDDEN,
                    &mut output,
                )
            } else {
                CryptUnprotectData(
                    &mut input,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    UI_FORBIDDEN,
                    &mut output,
                )
            };
            if result == 0 || output.data.is_null() {
                return Err(err);
            }
            let data = std::slice::from_raw_parts_mut(output.data, output.len as usize);
            let answer = if data.is_empty() || data.len() > MAX_INDEX {
                Err(err)
            } else {
                Ok(Sensitive(data.to_vec()))
            };
            if !protect {
                wipe(data);
            }
            LocalFree(output.data.cast());
            answer
        }
    }
    pub(super) fn seal_data(bytes: &mut [u8]) -> ClipResult<Sensitive> {
        dpapi(bytes, true)
    }
    pub(super) fn open_data(bytes: &mut [u8]) -> ClipResult<Sensitive> {
        dpapi(bytes, false)
    }

    #[cfg(test)]
    #[test]
    fn dpapi_same_user_round_trip() {
        let mut demo = b"test-only sample for Windows".to_vec();
        let mut saved = seal_data(&mut demo).unwrap();
        assert_ne!(demo, saved.0);
        assert_eq!(demo, open_data(&mut saved.0).unwrap().0);
    }
    #[link(name = "wtsapi32")]
    unsafe extern "system" {
        fn WTSRegisterSessionNotification(h: H, flags: u32) -> i32;
        fn WTSUnRegisterSessionNotification(h: H) -> i32;
    }
    const RETRY_KEYS: usize = 7;
    const REBIND: usize = 8;
    unsafe fn restore_bindings(h: H, force: bool) {
        let again = with_app(|a| {
            if !a.watching_sessions {
                a.watching_sessions = WTSRegisterSessionNotification(h, 0) != 0;
            }
            let retry = renew_binding(
                &mut a.shortcut,
                a.win_v_wanted,
                force,
                |key| key.stop(h),
                || Shortcut::start(h),
            );
            if force && a.backup {
                UnregisterHotKey(h, 1);
                a.backup = false;
            }
            if !a.backup {
                a.backup = RegisterHotKey(h, 1, 0x4003, V_KEY) != 0;
            }
            retry || !a.watching_sessions || !a.backup
        })
        .unwrap_or(true);
        if again {
            SetTimer(h, RETRY_KEYS, 5000, 0);
        } else {
            KillTimer(h, RETRY_KEYS);
        }
        redraw(h);
    }
    unsafe extern "system" fn window(h: H, m: u32, w: usize, l: isize) -> isize {
        match m {
            0x0002 => {
                if with_app(|a| a.watching_sessions) == Some(true) {
                    WTSUnRegisterSessionNotification(h);
                }
                for id in 1..=BLUR_TRAY {
                    KillTimer(h, id);
                }
                RemovePropW(h, wide(SETUP_PROPERTY).as_ptr());
                RemovePropW(h, wide(VERSION_PROPERTY).as_ptr());
                RemoveClipboardFormatListener(h);
                if let Some(key) = with_app(|a| a.shortcut.take()).flatten() {
                    key.stop(h);
                }
                if with_app(|a| a.backup) == Some(true) {
                    UnregisterHotKey(h, 1);
                }
                notify(h, 2);
                PostQuitMessage(0);
            }
            SETUP_QUIT if w == 0 && l == 0 => {
                if with_app(|a| !a.modal) == Some(true) {
                    DestroyWindow(h);
                }
            }
            0x0010 => hide(h, false),
            0x0007 => {
                PostMessageW(h, FOCUS_FIELD, 0, 0);
            }
            FOCUS_FIELD => redraw(h),
            0x0111 if (w & 0xffff) == FIELD_ID && (w >> 16) == 0x300 => changed(h, l),
            0x0133 => {
                // WM_CTLCOLOREDIT
                if let Some(p) = with_app(|a| a.colors) {
                    SetTextColor(w as H, rgb(p.ink));
                    SetBkColor(w as H, rgb(p.card));
                    SetDCBrushColor(w as H, rgb(p.card));
                    return GetStockObject(18);
                }
                return DefWindowProcW(h, m, w, l);
            }
            0x0020 if l & 0xffff == 1 => {
                // WM_SETCURSOR, HTCLIENT
                let mut pt = Point::default();
                if GetCursorPos(&mut pt) != 0
                    && ScreenToClient(h, &mut pt) != 0
                    && with_app(|a| a.over_search(pt.x, pt.y)) == Some(true)
                {
                    SetCursor(LoadCursorW(0, 32513usize as *const u16));
                    return 1;
                }
                return DefWindowProcW(h, m, w, l);
            }
            0x0006 if w & 0xffff == 0 => {
                PostMessageW(h, BLUR, 0, 0);
            }
            BLUR => dismiss_if_inactive(h, true),
            0x0015 | 0x001a | 0x031a | 0x0320 => {
                // WM_SYSCOLORCHANGE, WM_SETTINGCHANGE, WM_THEMECHANGED, DWM color.
                // Read after Windows has finished applying all related preferences.
                PostMessageW(h, REFRESH, 0, 0);
                SetTimer(h, 3, 350, 0);
                return DefWindowProcW(h, m, w, l);
            }
            REFRESH => refresh_theme(h),
            0x02e0 | 0x007e => {
                if IsWindowVisible(h) != 0 {
                    SetTimer(h, 4, 60, 0);
                }
            }
            0x000f => paint(h),
            0x0014 => return 1,
            0x0100 => navigate(h, w, l),
            0x0102 if list_focused(h) => {
                if let Some(edit) = with_app(|a| a.field.hwnd)
                    && GetFocus() == edit
                {
                    SendMessageW(edit, m, w, l);
                }
            }
            0x0201 => {
                if with_app(|a| a.over_search(l as i16 as i32, (l >> 16) as i16 as i32))
                    == Some(true)
                {
                    if let Some(edit) = with_app(|a| {
                        a.field.editing = true;
                        a.field.hwnd
                    }) {
                        SetFocus(edit);
                    }
                    redraw(h);
                }
                let hit = with_app(|a| {
                    a.pressed = a.hit(l);
                    a.pressed.is_some()
                });
                if hit == Some(true) {
                    SetCapture(h);
                    InvalidateRect(h, null(), 0);
                }
            }
            0x0202 => {
                let action =
                    with_app(|a| a.pressed.take().filter(|t| Some(*t) == a.hit(l))).flatten();
                ReleaseCapture();
                InvalidateRect(h, null(), 0);
                if let Some(t) = action {
                    activate(h, t);
                }
            }
            0x0215 | 0x001f => {
                with_app(|a| a.pressed = None);
                InvalidateRect(h, null(), 0);
            }
            0x020a => {
                let delta = (w >> 16) as i16;
                with_app(|a| {
                    if a.settings || delta == 0 {
                        return;
                    }
                    let max = a.list_len().saturating_sub(ROWS);
                    a.first = if delta < 0 {
                        (a.first + 1).min(max)
                    } else {
                        a.first.saturating_sub(1)
                    };
                    a.selected = a.selected.clamp(
                        a.first,
                        (a.first + ROWS - 1).min(a.list_len().saturating_sub(1)),
                    );
                });
                redraw(h);
            }
            0x007b => set_screen(h, true),
            TRAY_MSG if w == 1 => receive_tray(h, l),
            TRAY_WAKE => {} // Drained by the outer message loop.
            REOPEN => show(h, false),
            TOGGLE => {
                if with_app(|a| a.shortcut.is_some()) == Some(true) {
                    toggle(h);
                }
            }
            0x0312 if w == 1 || w == 2 => toggle(h),
            WM_READY => {
                if with_app(|a| a.drain()).is_none() {
                    SetTimer(h, 5, 30, 0);
                }
                redraw(h);
            }
            0x0113 if w == 6 => {
                with_app(|a| a.inspect_current(h));
                redraw(h);
            }
            0x0113 if w == 5 => {
                if with_app(|a| a.drain()).is_some() {
                    KillTimer(h, 5);
                }
                redraw(h);
            }
            0x031d => {
                if with_app(|a| a.capture(h, true)).is_none() {
                    SetTimer(h, 1, 80, 0);
                }
                redraw(h);
            }
            0x0113 if w == 1 => {
                with_app(|a| a.capture(h, false));
                redraw(h);
            }
            0x0113 if w == 2 => {
                if notify(h, 0) || notify(h, 1) {
                    KillTimer(h, 2);
                }
            }
            0x0113 if w == 3 => {
                KillTimer(h, 3);
                refresh_theme(h);
            }
            0x0113 if w == 4 => {
                KillTimer(h, 4);
                if IsWindowVisible(h) != 0 {
                    place(h);
                    redraw(h);
                }
            }
            0x0113 if w == DAILY => check_updates(h, false),
            0x0113 if w == POLL_CHECK => finish_check(h),
            0x0113 if w == BLUR_TRAY => {
                if IsWindowVisible(h) != 0 {
                    KillTimer(h, BLUR_TRAY);
                    dismiss_if_inactive(h, false);
                } else if with_app(|a| a.tray_gesture.waiting()) != Some(true) || !in_tray(h) {
                    KillTimer(h, BLUR_TRAY);
                    with_app(|a| a.tray_gesture.leave_shell());
                }
            }
            0x0113 if w == REBIND || w == RETRY_KEYS => {
                KillTimer(h, w);
                restore_bindings(h, w == REBIND);
            }
            _ if (m == WM_POWERBROADCAST || m == WM_WTSSESSION_CHANGE || m >= 0xc000)
                && shell_resumed(m, w, with_app(|a| a.taskbar).unwrap_or_default()) =>
            {
                // Resume broadcasts often arrive in pairs. Wait briefly for
                // Explorer and the input desktop before replacing the binding.
                SetTimer(h, REBIND, 350, 0);
                if m == WM_POWERBROADCAST {
                    return 1;
                }
                if m == WM_WTSSESSION_CHANGE {
                    return 0;
                }
                if !notify(h, 0) && !notify(h, 1) {
                    SetTimer(h, 2, 2000, 0);
                }
            }
            _ => return DefWindowProcW(h, m, w, l),
        }
        0
    }
    struct MutexGuard(H);
    impl Drop for MutexGuard {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
    unsafe fn run() -> Result<(), String> {
        if SetProcessDpiAwarenessContext(-4) == 0 {
            SetProcessDPIAware();
        }
        let class_name = wide(CLASS);
        let gate_name = wide(r"Local\PrivateClipboard.Rust.Tray.1");
        let gate = CreateMutexW(0, 0, gate_name.as_ptr());
        let exists = GetLastError() == 183;
        if gate == 0 {
            return Err("Could not check for a running copy.".into());
        }
        let _gate = MutexGuard(gate);
        if exists {
            let other = FindWindowW(class_name.as_ptr(), null());
            if other != 0 && GetPropW(other, wide(VERSION_PROPERTY).as_ptr()) == 19 {
                PostMessageW(other, REOPEN, 0, 0);
            } else {
                return Err("Another version is running. Right-click its tray icon, choose Quit Private Clipboard, then start this version again.".into());
            }
            return Ok(());
        }

        let instance = GetModuleHandleW(null());

        // Load both system sizes from the same group that File Explorer sees.
        // LR_SHARED gives Windows ownership. The color-adaptive tray icon is separate.
        const APP_ICON: *const u16 = 101usize as *const u16;
        const IMAGE_ICON: u32 = 1;
        const LR_SHARED: u32 = 0x8000;
        let load_icon = |cx, cy| {
            LoadImageW(
                instance,
                APP_ICON,
                IMAGE_ICON,
                GetSystemMetrics(cx),
                GetSystemMetrics(cy),
                LR_SHARED,
            )
        };
        let class = Class {
            size: size_of::<Class>() as u32,
            style: 0,
            proc: window,
            cls_extra: 0,
            wnd_extra: 0,
            instance,
            icon: load_icon(11, 12),       // SM_CXICON, SM_CYICON
            small_icon: load_icon(49, 50), // SM_CXSMICON, SM_CYSMICON
            cursor: LoadCursorW(0, 32512usize as *const u16),
            background: 0,
            menu: null(),
            name: class_name.as_ptr(),
        };
        if RegisterClassExW(&class) == 0 {
            return Err("Could not register the window.".into());
        }
        let h = CreateWindowExW(
            0x80,
            class_name.as_ptr(),
            wide(NAME).as_ptr(),
            0x82000000, // WS_POPUP | WS_CLIPCHILDREN
            0,
            0,
            WIDTH,
            HEIGHT,
            0,
            0,
            instance,
            0,
        );
        if h == 0 {
            return Err("Could not open the history window.".into());
        }
        let mut app = App::load(h)?;
        app.field.hwnd = create_field(h, instance)?;
        let icon = clipboard_icon(instance, app.colors);
        if icon == 0 {
            return Err("Could not create the tray icon.".into());
        }
        app.icon = icon;
        SetPropW(h, wide(VERSION_PROPERTY).as_ptr(), 19);
        SetPropW(h, wide(SETUP_PROPERTY).as_ptr(), 1);
        frame(h, app.colors);
        if AddClipboardFormatListener(h) == 0 {
            return Err("Could not listen for clipboard changes.".into());
        }
        app.sequence = GetClipboardSequenceNumber();
        let background = std::env::args_os().any(|arg| arg == "--tray");
        let offer = app.startup.offer_repair(background);
        STATE.with(|state| *state.borrow_mut() = Some(app));
        restore_bindings(h, false);
        let tray = notify(h, 0);
        schedule_checks(h);
        if !tray {
            SetTimer(h, 2, 2000, 0);
        }
        if !background {
            show(h, false);
            if offer {
                offer_startup_repair(h);
            }
        } else if !tray && with_app(|a| a.shortcut.is_none() && !a.backup) == Some(true) {
            show(h, false);
        }
        let mut msg: Msg = zeroed();
        let result = loop {
            match GetMessageW(&mut msg, 0, 0, 0) {
                -1 => {
                    DestroyWindow(h);
                    break Err("Windows message loop failed.".into());
                }
                0 => break Ok(()),
                _ => {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                    drain_tray(h);
                }
            }
        };
        if let Some(app) = STATE.with(|s| s.borrow_mut().take()) {
            DestroyIcon(app.icon);
            if app.field.font != 0 {
                DeleteObject(app.field.font);
            }
        }
        result
    }
    pub(super) fn main() {
        unsafe {
            let initialized = RoInitialize(0) >= 0;
            if let Err(err) = run() {
                notice(&err);
            }
            if initialized {
                RoUninitialize();
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_unique_entries_survive() {
        let mut entries = vec![];
        for n in 0..105 {
            add_item(&mut entries, n.to_string().into());
        }
        add_item(&mut entries, "82".into());
        assert_eq!(entries.len(), 105);
        assert_eq!(entries[0], "82");
        assert_eq!(entries[1], "104");
        assert_eq!(entries[104], "0");
    }
    #[test]
    fn preview_does_not_change_text() {
        let text = "one\nline\t\u{1f600}";
        assert_eq!(preview(text), "one line \u{1f600}");
        assert!(text.contains('\n'));
    }
    #[test]
    fn only_click_cards() {
        assert_eq!(row_at(24, FIRST), Some(0));
        assert_eq!(row_at(24, FIRST - 1), None);
        assert_eq!(row_at(24, FIRST + CARD + 1), None);
        assert_eq!(row_at(24, FIRST + 3 * STEP + CARD - 1), Some(3));
        assert_eq!(row_at(24, FIRST + 4 * STEP), None);
    }
    #[test]
    fn overwrite_test_history() {
        let file = std::env::temp_dir().join(format!(
            "private-clipboard-test-{}.json",
            std::process::id()
        ));
        assert!(!file.exists());
        store(&file, &["first".into()]).unwrap();
        let entries: Vec<Entry> = vec!["line one\nline two".into(), "\u{00f1}".into()];
        store(&file, &entries).unwrap();
        let saved = load_history(&file).unwrap();
        fs::remove_file(&file).unwrap();
        assert_eq!(entries, saved);
    }
    #[test]
    fn win_v_once_until_released() {
        use KeyAction::*;
        let mut keys = WinV::default();
        assert_eq!(keys.handle(V_KEY, false, true, false), Toggle);
        for _ in 0..50 {
            assert_eq!(keys.handle(V_KEY, false, true, false), Consume);
        }
        assert_eq!(keys.handle(V_KEY, true, true, false), Consume);
        assert_eq!(keys.handle(V_KEY, false, true, false), Toggle);
    }
    #[test]
    fn win_released_before_v_never_leaks_a_v() {
        use KeyAction::*;
        let mut keys = WinV::default();
        assert_eq!(keys.handle(V_KEY, false, true, false), Toggle);
        assert_eq!(keys.handle(V_KEY, false, false, false), Consume);
        assert_eq!(keys.handle(V_KEY, true, false, false), Consume);
        assert_eq!(keys.handle(V_KEY, false, false, false), Pass);
        assert_eq!(keys.handle(V_KEY, true, false, false), Pass);
    }
    #[test]
    fn unrelated_chords_untouched() {
        use KeyAction::*;
        for key in 1..=255 {
            for win in [false, true] {
                for extra in [false, true] {
                    if key == V_KEY && win && !extra {
                        continue;
                    }
                    let mut v = WinV::default();
                    assert_eq!(v.handle(key, false, win, extra), Pass);
                    assert_eq!(v.handle(key, true, win, extra), Pass);
                }
            }
        }
    }
    #[test]
    fn no_suppression_of_other_keys_during_chord() {
        let mut v = WinV::default();
        v.handle(V_KEY, false, true, false);
        for k in [0x5b, 0x5c, 0x57, 0x43, 0x11, 0x10, 0x12, 0x1b] {
            assert_eq!(v.handle(k, true, true, false), KeyAction::Pass);
        }
    }
    #[test]
    fn clear_button_is_dashboard_only_even_with_no_matching_rows() {
        for (x, y) in [(262, 48), (381, 73), (326, 60), (371, 49)] {
            assert_eq!(
                target(x, y, false, 0, 0, 42),
                Some(Target::ClearHistory(42))
            );
            assert_eq!(target(x, y, true, 0, 3, 42), None);
        }
        for (x, y) in [(261, 56), (382, 55), (364, 47), (364, 74), (365, 90)] {
            assert_eq!(target(x, y, false, 0, 3, 42), None);
        }
    }
    #[test]
    fn new_copy_invalidates_clear_button_press_at_common_dpis() {
        for dpi in [96, 120, 144, 168, 192, 216, 240, 288, 384] {
            let mouse = |n| scale(n, dpi) * 96 / dpi;
            let hit = |revision| target(mouse(320), mouse(60), false, 0, 3, revision);
            assert_eq!(hit(10), Some(Target::ClearHistory(10)));
            assert_ne!(hit(10), hit(11));
        }
    }
    #[test]
    fn settings_ends_at_seventh_row() {
        assert_eq!(option_at(50, OPTION_TOP + 6 * OPTION_STEP + 26), Some(6));
        assert_eq!(option_at(50, OPTION_TOP + 7 * OPTION_STEP + 26), None);
        assert_eq!(navigate_index(0x23, 0, SETTINGS), 6);
    }
    #[test]
    fn custom_mode_keeps_taskbar_separate() {
        let a = palette(false, 0x0078d4, true);
        let b = palette(false, 0x0078d4, false);
        let c = palette(true, 0x0078d4, false);
        assert_eq!(a.bg, b.bg);
        assert_eq!((a.icon, a.icon_ink), (0, 0xffffff));
        assert_eq!((b.icon, b.icon_ink), (0xffffff, 0));
        assert_ne!(a.icon, b.icon);
        assert_eq!(b.icon, c.icon);
        assert_ne!(b.bg, c.bg);
        assert!(luminance(b.bg) > luminance(b.ink));
        assert!(luminance(c.bg) < luminance(c.ink));
    }
    #[test]
    fn high_contrast_uses_exact_system_colors() {
        let p = high_palette(0x100821, 0xffe000, 0x405010, 0xffffff);
        assert_eq!(
            (p.bg, p.ink, p.pick, p.pick_ink),
            (0x100821, 0xffe000, 0x405010, 0xffffff)
        );
        assert_eq!(p.card, p.bg);
        assert_eq!(p.pick_accent, p.pick_ink);
        assert_eq!((p.icon, p.icon_ink), (0xffffff, 0));
        assert!(p.high);
    }
    #[test]
    fn accent_contrast_on_dark_and_light() {
        for r in (0..=255).step_by(17) {
            for g in (0..=255).step_by(17) {
                for b in (0..=255).step_by(17) {
                    let accent = r << 16 | g << 8 | b;
                    for dark in [true, false] {
                        let p = palette(dark, accent, !dark);
                        for (fg, bg) in [
                            (p.ink, p.bg),
                            (p.ink, p.card),
                            (p.muted, p.bg),
                            (p.muted, p.card),
                            (p.pick_ink, p.pick),
                            (p.accent, p.bg),
                            (p.pick_accent, p.pick),
                            (p.icon_ink, p.icon),
                        ] {
                            assert!(
                                contrast(fg, bg) >= 4.5,
                                "{fg:06x} on {bg:06x}, accent {accent:06x}"
                            );
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn windows_colors_round_trip() {
        assert_eq!(rgb(0x123456), 0x563412);
        for c in [0xff8000, 0xff, 0x6633ff, 0xffffff, 0] {
            assert_eq!(rgb(rgb(c)), c);
        }
    }
    #[test]
    fn click_cancels_if_content_changes() {
        let down = target(60, FIRST + 20, false, 0, 3, 45);
        assert_eq!(down, Some(Target::Entry(0, 45)));
        assert_ne!(down, target(60, FIRST + 20, false, 0, 3, 46));
        assert_ne!(down, target(60, FIRST + 20, false, 1, 10, 45));
        assert_ne!(down, target(60, FIRST + 20, true, 0, 3, 45));
        assert_eq!(None, target(60, FIRST + 20, false, 0, 0, 45));
    }
    #[test]
    fn settings_and_card_hit_boxes_at_common_dpis() {
        for dpi in [96, 120, 144, 168, 192, 216, 240, 288, 384] {
            let mouse = |n| scale(n, dpi) * 96 / dpi;
            for i in 0..SETTINGS {
                let y = mouse(OPTION_TOP + i as i32 * OPTION_STEP + 22);
                assert_eq!(
                    target(mouse(100), y, true, 0, 0, 0),
                    Some(Target::Option(i))
                );
            }
            for i in 0..ROWS {
                let y = mouse(FIRST + i as i32 * STEP + 29);
                assert_eq!(
                    target(mouse(115), y, false, 95, 100, 1),
                    Some(Target::Entry(95 + i, 1))
                );
            }
            assert_eq!(
                target(mouse(372), mouse(29), true, 0, 0, 0),
                Some(Target::Close)
            );
            assert_eq!(
                target(mouse(326), mouse(29), false, 0, 0, 0),
                Some(Target::More)
            );
        }
        assert_eq!(option_at(50, FIRST + 380), None);
    }
    #[test]
    fn navigation_never_scrolls_past_last_entry() {
        for len in 0..=100 {
            for start in [0, 1, 5, 55, 99, 100] {
                for key in [33, 34, 35, 36, 38, 40] {
                    let n = navigate_index(key, start, len);
                    let (sel, top) = selected_range(n, start, len);
                    assert!(sel <= len.saturating_sub(1));
                    assert!(top <= len.saturating_sub(ROWS));
                    assert!((top..top + ROWS).contains(&sel));
                }
            }
        }
    }
    #[test]
    fn bad_history_is_preserved() {
        let file =
            std::env::temp_dir().join(format!("private-clipboard-bad-{}.json", std::process::id()));
        assert!(!file.exists());
        assert!(load_history(&file).unwrap().is_empty());
        fs::write(&file, b"{broken").unwrap();
        assert!(load_history(&file).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"{broken");
        fs::remove_file(&file).unwrap();
    }
    #[test]
    fn failed_write_keeps_existing_history() {
        let file = std::env::temp_dir().join(format!(
            "private-clipboard-safe-{}.json",
            std::process::id()
        ));
        let tmp = file.with_extension("tray.tmp");
        assert!(!file.exists() && !tmp.exists());
        store(&file, &["original".into()]).unwrap();
        fs::create_dir(&tmp).unwrap();
        assert!(store(&file, &["replacement".into()]).is_err());
        assert_eq!(load_history(&file).unwrap(), ["original"]);
        fs::remove_dir(&tmp).unwrap();
        fs::remove_file(&file).unwrap();
    }
    #[test]
    fn preview_handles_long_multibyte_text() {
        let t = "😀".repeat(1000);
        assert_eq!(preview(&t), "😀".repeat(300));
        assert_eq!(preview("    \t\n\r"), "(Whitespace)");
        assert_eq!(preview("  A \n \t  B C "), "A B C");
    }
    #[test]
    fn injected_keys_are_ignored() {
        for flags in [0x10, 0x12, 0x90, 0x92, 0x02] {
            assert!(!is_physical_v(V_KEY, flags));
        }
        assert!(is_physical_v(V_KEY, 0));
        assert!(is_physical_v(V_KEY, 0x80));
        assert!(!is_physical_v(0xe8, 0));
        assert!(!is_physical_v(0x43, 0));
    }
    #[test]
    fn preserve_pause_and_win_v_choices_on_restart() {
        let dir =
            std::env::temp_dir().join(format!("private-clipboard-pref-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        assert_eq!(
            Preferences::load(&dir).unwrap(),
            Preferences {
                paused: false,
                win_v: true,
                updates: Default::default()
            }
        );
        let path = dir.join("history.json");
        store(&path, &["first".into()]).unwrap();
        for paused in [false, true] {
            for win_v in [false, true] {
                let choice = Preferences {
                    paused,
                    win_v,
                    updates: Default::default(),
                };
                choice.save(&dir).unwrap();
                assert_eq!(Preferences::load(&dir).unwrap(), choice);
                assert_eq!(load_history(&path).unwrap(), ["first"]);
            }
        }
        fs::write(dir.join("preferences.json"), b"{").unwrap();
        assert!(Preferences::load(&dir).is_err());
        fs::remove_file(path).unwrap();
        fs::remove_file(dir.join("preferences.json")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
#[cfg(test)]
mod image_tests {
    use super::*;
    use image::Rgba;
    struct TestDir(PathBuf);
    impl TestDir {
        fn fresh() -> Self {
            use std::sync::atomic::{AtomicUsize, Ordering};
            static COUNTER: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "pc-image-tests-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
        fn path(&self) -> PathBuf {
            self.0.join("history.json")
        }
    }
    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn pattern(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| {
            Rgba([x as u8, y as u8, (x ^ y) as u8, (3 * x + 5 * y) as u8])
        })
    }
    fn snap(img: &RgbaImage) -> Snapshot {
        Snapshot::Encoded(encode_png(img).unwrap())
    }
    fn first_pic(a: &Archive) -> &Picture {
        match &a.items[0] {
            Entry::Image(p) => p,
            _ => panic!("Expected an image."),
        }
    }
    #[test]
    fn migrated_mixed_history_restores_every_pixel_after_restart() {
        let tmp = TestDir::fresh();
        fs::write(tmp.path(), r#"["before upgrade","two"]"#).unwrap();
        let mut a = Archive::open(tmp.path()).unwrap();
        let src = pattern(720, 405);
        a.capture(snap(&src)).unwrap();
        let reopened = Archive::open(tmp.path()).unwrap();
        assert_eq!(reopened.items.len(), 3);
        assert_eq!(reopened.items[1], "before upgrade");
        let p = first_pic(&reopened);
        assert_eq!((p.w, p.h), (720, 405));
        assert_eq!(p.thumbnail(&tmp.path()).unwrap().dimensions(), (263, 148));
        assert_eq!(p.thumbnail(&tmp.path()).unwrap(), make_thumb(&src));
        let (png, dib) = restore_picture(&tmp.path(), p).unwrap();
        assert_eq!(decode_dib(&dib).unwrap(), src);
        assert_eq!(decode_blob(&png, MAX_PIXELS).unwrap(), src);
    }
    #[test]
    fn clear_deletes_full_and_preview_only() {
        let tmp = TestDir::fresh();
        let mut a = Archive::open(tmp.path()).unwrap();
        a.capture(snap(&pattern(42, 37))).unwrap();
        let pic = first_pic(&a).clone();
        assert!(!img_dir(&a.path).exists());
        fs::create_dir(img_dir(&a.path)).unwrap();
        let unrelated = img_dir(&a.path).join("holiday.png");
        fs::write(&unrelated, b"leave alone").unwrap();
        a.clear(a.revision).unwrap();
        assert!(pic.bytes(&a.path, false).is_err() && pic.bytes(&a.path, true).is_err());
        assert_eq!(fs::read(unrelated).unwrap(), b"leave alone");
        assert!(load_history(&tmp.path()).unwrap().is_empty());
    }
    #[test]
    fn duplicate_pixels_keep_one_image_when_formats_differ() {
        let tmp = TestDir::fresh();
        let mut a = Archive::open(tmp.path()).unwrap();
        let src = pattern(99, 12);
        a.capture(snap(&src)).unwrap();
        let id = first_pic(&a).key;
        a.capture(Snapshot::Text("text".into())).unwrap();
        a.capture(Snapshot::Dib(encode_dibv5(&src))).unwrap();
        assert_eq!(first_pic(&a).key, id);
        assert_eq!(a.items.len(), 2);
        assert!(!img_dir(&a.path).exists());
        assert_eq!(a.items[1], "text");
    }
    #[test]
    fn old_images_and_thumbnails_survive_new_entries() {
        let tmp = TestDir::fresh();
        let mut a = Archive::open(tmp.path()).unwrap();
        for i in 1..=42 {
            a.capture(snap(&pattern(i, 10))).unwrap();
        }
        for i in 0..80 {
            a.capture(Snapshot::Text(i.to_string())).unwrap();
        }
        let reopened = Archive::open(tmp.path()).unwrap();
        assert_eq!(reopened.items.len(), 122);
        let Entry::Image(oldest) = reopened.items.last().unwrap() else {
            panic!()
        };
        assert_eq!(
            oldest.thumbnail(&tmp.path()).unwrap(),
            make_thumb(&pattern(1, 10))
        );
        assert_eq!(
            decode_blob(&oldest.bytes(&tmp.path(), false).unwrap(), MAX_PIXELS).unwrap(),
            pattern(1, 10)
        );
    }
    #[test]
    fn reject_image_path_traversal() {
        let tmp = TestDir::fresh();
        fs::write(
            tmp.path(),
            r#"[{"image":"../secrets","width":1,"height":1}]"#,
        )
        .unwrap();
        assert!(Archive::open(tmp.path()).is_err());
    }
    #[test]
    fn missing_preview_regenerated_missing_full_does_not_break_text() {
        let tmp = TestDir::fresh();
        let mut a = Archive::open(tmp.path()).unwrap();
        a.capture(Snapshot::Text("saved".into())).unwrap();
        let src = pattern(55, 301);
        a.capture(snap(&src)).unwrap();
        let db = rusqlite::Connection::open(tmp.path()).unwrap();
        db.execute("UPDATE images SET thumb=zeroblob(42)", [])
            .unwrap();
        let reopened = Archive::open(tmp.path()).unwrap();
        assert_eq!(
            first_pic(&reopened).thumbnail(&tmp.path()).unwrap(),
            make_thumb(&src)
        );
        db.execute("UPDATE images SET png=zeroblob(42)", [])
            .unwrap();
        assert!(restore_picture(&tmp.path(), first_pic(&reopened)).is_err());
        let mut recovered = Archive::open(tmp.path()).unwrap();
        assert_eq!(recovered.items[1], "saved");
        recovered.clear(0).unwrap();
        assert!(load_history(&tmp.path()).unwrap().is_empty());
    }
    #[test]
    fn failed_index_write_keeps_previous_history_and_rolls_back_image() {
        let tmp = TestDir::fresh();
        let mut a = Archive::open(tmp.path()).unwrap();
        a.capture(Snapshot::Text("first".into())).unwrap();
        let db = rusqlite::Connection::open(tmp.path()).unwrap();
        db.execute_batch("CREATE TRIGGER disk_full BEFORE INSERT ON images BEGIN SELECT RAISE(ABORT,'disk full'); END;").unwrap();
        assert!(a.capture(snap(&pattern(60, 30))).is_err());
        assert_eq!(load_history(&a.path).unwrap(), ["first"]);
        assert_eq!(a.items, ["first"]);
    }
    #[test]
    fn portrait_landscape_and_panorama_fit_without_stretch() {
        assert_eq!(fit(1920, 1080, 156, 74), (132, 74));
        assert_eq!(fit(1080, 1920, 156, 74), (42, 74));
        assert_eq!(fit(90, 90, 156, 74), (74, 74));
        assert_eq!(fit(10000, 1, 156, 74), (156, 1));
        assert_eq!(fit(1, 10000, 156, 74), (1, 74));
        assert_eq!(make_thumb(&pattern(1, 1)).dimensions(), (1, 1));
    }
    #[test]
    fn preview_channel_order_and_hidden_rgb() {
        let mut thumb = RgbaImage::new(3, 1);
        thumb.put_pixel(0, 0, Rgba([255, 0, 1, 255]));
        thumb.put_pixel(1, 0, Rgba([11, 22, 33, 0]));
        thumb.put_pixel(2, 0, Rgba([255, 255, 255, 128]));
        assert_eq!(
            preview_bgr(&thumb, 0),
            [1, 0, 255, 255, 0, 0, 0, 255, 128, 128, 128, 255]
        );
        assert_eq!(
            &preview_bgr(&thumb, 0x123456)[4..8],
            &[0x56, 0x34, 0x12, 255]
        );
        assert_eq!(thumb.get_pixel(1, 0), &Rgba([11, 22, 33, 0]));
    }
    #[test]
    fn win32_bitmap_row_padding_and_bottom_up_order() {
        let mut b = vec![0; 40];
        b[0] = 40;
        b[4] = 1;
        b[8] = 2;
        b[12] = 1;
        b[14] = 24;
        b.extend([255, 0, 0, 44, 0, 0, 255, 88]);
        let result = decode_dib(&b).unwrap();
        assert_eq!(result.as_raw(), &[255, 0, 0, 255, 0, 0, 255, 255]);
        b[8..12].copy_from_slice(&(-2i32).to_le_bytes());
        assert_eq!(
            decode_dib(&b).unwrap().as_raw(),
            &[0, 0, 255, 255, 255, 0, 0, 255]
        );
    }
    #[test]
    fn rgb32_padding_is_not_an_alpha_channel() {
        let mut b = vec![0; 40];
        b[0] = 40;
        b[4] = 1;
        b[8] = 1;
        b[12] = 1;
        b[14] = 32;
        b.extend([10, 20, 30, 0]);
        assert_eq!(decode_dib(&b).unwrap().as_raw(), &[30, 20, 10, 255]);
    }
    #[test]
    fn clipboard_text_full_png_and_thumbnail_are_ciphertext() {
        let tmp = TestDir::fresh();
        let mut a = Archive::open(tmp.path()).unwrap();
        let sample = "Unique synthetic needle 234510 for disk test";
        a.capture(Snapshot::Text(sample.into())).unwrap();
        let src = pattern(432, 123);
        a.capture(snap(&src)).unwrap();
        let bytes = fs::read(tmp.path()).unwrap();
        let png = encode_png(&src).unwrap();
        let thumb = encode_png(&make_thumb(&src)).unwrap();
        for sensitive in [sample.as_bytes(), &png, &thumb, b"\x89PNG\r\n\x1a\n"] {
            assert!(!bytes.windows(sensitive.len()).any(|b| b == sensitive));
        }
        let pic = first_pic(&a);
        assert_eq!(pic.bytes(&a.path, false).unwrap(), png);
        assert_eq!(pic.bytes(&a.path, true).unwrap(), thumb);
        assert_eq!(fs::read_dir(&tmp.0).unwrap().count(), 1);
    }
    #[test]
    fn bad_images_do_not_replace_history() {
        let tmp = TestDir::fresh();
        let mut a = Archive::open(tmp.path()).unwrap();
        a.capture(Snapshot::Text("first".into())).unwrap();
        let mut b = encode_dibv5(&pattern(8, 8));
        assert!(decode_dib(&b[..b.len() - 1]).is_err());
        b[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(a.capture(Snapshot::Dib(b)).is_err());
        assert!(
            a.capture(Snapshot::Encoded(b"\x89PNG\r\n\x1a\n".to_vec()))
                .is_err()
        );
        assert!(dimensions(8192, 8192, MAX_PIXELS).is_err());
        assert!(dimensions(0, 8, MAX_PIXELS).is_err());
        assert_eq!(load_history(&a.path).unwrap(), ["first"]);
    }
    #[test]
    fn copied_files_persist_after_source_disappears() {
        let tmp = TestDir::fresh();
        let mut a = Archive::open(tmp.path()).unwrap();
        for ext in ["png", "JPG", "bmp", "webp"] {
            let file = tmp.0.join(format!("source.{ext}"));
            let src = pattern(24, 18);
            let rgb = DynamicImage::ImageRgba8(src).into_rgb8();
            rgb.save_with_format(&file, image_format(&file).unwrap())
                .unwrap();
            let pixels = decode_blob(&fs::read(&file).unwrap(), MAX_PIXELS).unwrap();
            a.capture(Snapshot::LocalFile(file.clone())).unwrap();
            fs::remove_file(file).unwrap();
            let (png, _) = restore_picture(&tmp.path(), first_pic(&a)).unwrap();
            assert_eq!(decode_blob(&png, MAX_PIXELS).unwrap(), pixels);
        }
    }
    #[test]
    fn worker_preserves_order_prevents_stale_clear_and_finishes_on_quit() {
        let tmp = TestDir::fresh();
        let archive = Archive::open(tmp.path()).unwrap();
        let mut worker = Worker::start(archive, || {}).unwrap();
        worker.submit(Work::Add(snap(&pattern(120, 85)))).unwrap();
        worker
            .submit(Work::Add(Snapshot::Text("new".into())))
            .unwrap();
        worker.submit(Work::Clear(0)).unwrap();
        worker.finish();
        assert_eq!(worker.poll().unwrap().revision, 1);
        assert_eq!(worker.poll().unwrap().revision, 2);
        let response = worker.poll().unwrap();
        assert!(response.result.is_err());
        assert_eq!(worker.pending, 0);
        assert_eq!(worker.bytes, 0);
        let archive = Archive::open(tmp.path()).unwrap();
        assert_eq!(archive.items[0], "new");
        assert!(archive.items[1].key().is_some());
    }
    #[test]
    fn utf16_and_windows_history_opt_out() {
        let bytes: Vec<u8> = "Line\r\n🖼️\0unused"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(clipboard_text(&bytes).unwrap(), "Line\r\n🖼️");
        assert!(history_permitted(&[1, 0, 0, 0, 0, 0]));
        for b in [&[][..], &[0, 0, 0, 0], &[1], &[2, 0, 0, 0]] {
            assert!(!history_permitted(b));
        }
    }
    #[test]
    #[ignore = "writes 260+ MiB, run using cargo test --release -- --include-ignored"]
    fn images_survive_the_previous_256_mib_budget() {
        use chacha20poly1305::aead::{OsRng, rand_core::RngCore};
        let tmp = TestDir::fresh();
        let mut a = Archive::open(tmp.path()).unwrap();
        let mut src = RgbaImage::new(1536, 1536);
        OsRng.fill_bytes(src.as_mut());
        let oldest = src.clone();
        for i in 0..31 {
            src.as_mut()[0] = i;
            a.capture(Snapshot::Dib(encode_dibv5(&src))).unwrap();
        }
        drop(a);
        assert!(tmp.path().metadata().unwrap().len() > 256 * 1024 * 1024);
        let reopened = Archive::open(tmp.path()).unwrap();
        assert_eq!(reopened.items.len(), 31);
        let Entry::Image(old) = &reopened.items[30] else {
            panic!()
        };
        let (png, _) = restore_picture(&tmp.path(), old).unwrap();
        let mut expected = oldest;
        expected.as_mut()[0] = 0;
        assert_eq!(decode_blob(&png, MAX_PIXELS).unwrap(), expected);
    }
    #[test]
    fn desktop_screenshot_1440p_full_size_after_reload() {
        let tmp = TestDir::fresh();
        let src = RgbaImage::from_fn(2560, 1440, |x, y| {
            let c = if (x / 32 + y / 18) % 2 == 0 {
                0x94
            } else {
                0x29
            };
            Rgba([c, (y / 6) as u8, (x / 10) as u8, 255])
        });
        let mut archive = Archive::open(tmp.path()).unwrap();
        let mut dib = encode_dibv5(&src);
        dib[16..20].fill(0);
        for p in dib[124..].chunks_exact_mut(4) {
            p[3] = 0;
        }
        archive.capture(Snapshot::Dib(dib)).unwrap();
        drop(archive);
        let reopened = Archive::open(tmp.path()).unwrap();
        let pic = first_pic(&reopened);
        assert_eq!(pic.thumbnail(&tmp.path()).unwrap().dimensions(), (263, 148));
        let (png, dib) = restore_picture(&tmp.path(), pic).unwrap();
        assert_eq!(decode_dib(&dib).unwrap(), src);
        assert_eq!(decode_blob(&png, MAX_PIXELS).unwrap(), src);
    }
}
#[cfg(test)]
mod history_tests {
    use super::*;
    struct Temp(PathBuf);
    impl Temp {
        fn make() -> Self {
            use std::sync::atomic::{AtomicUsize, Ordering};
            static N: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "ordinary-clips-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn file(&self) -> PathBuf {
            self.0.join("history.dpapi")
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn sample(data: &mut [u8]) -> ClipResult<Sensitive> {
        Ok(Sensitive(data.to_vec()))
    }
    fn old(entries: &[&str]) -> Vec<u8> {
        let mut bytes = b"PrivateClipboard pins 1\0".to_vec();
        bytes.extend_from_slice(&(entries.len() as u32).to_le_bytes());
        for entry in entries {
            let data = text_to_clipboard(entry);
            bytes.extend_from_slice(&((data.len() / 2) as u16).to_le_bytes());
            bytes.extend_from_slice(&data);
        }
        bytes
    }
    #[test]
    fn copy_display_select_and_paste_exact_string() {
        for text in [
            "a&b!#",
            "🐈Ü漢字 $%&*",
            "  demo  #@!  ",
            "a\\^|<>()~@/",
            "••••",
            "0123456",
        ] {
            let raw = text_to_clipboard(text);
            assert!(raw.ends_with(&[0, 0]));
            let on_clipboard = clipboard_text(&raw).unwrap();
            assert_eq!(display_text(&on_clipboard), text);
            assert_eq!(text_to_clipboard(&on_clipboard), raw);
        }
    }
    #[test]
    fn no_special_password_length_or_multiline_restriction() {
        let t = Temp::make();
        let (mut archive, _) = Archive::upgrade(t.file(), sample).unwrap();
        let text = "Long Demo 🦀&\n".repeat(150);
        archive.capture(Snapshot::Text(text.clone())).unwrap();
        assert!(display_text(&text).len() < text.len());
        let reopened = Archive::open(t.file()).unwrap();
        assert_eq!(reopened.items, [text.as_str()]);
        assert_eq!(clipboard_text(&text_to_clipboard(&text)).unwrap(), text);
    }
    #[test]
    fn old_entries_move_like_any_other_copy_and_clear_once() {
        let t = Temp::make();
        let source = t.0.join("passwords.dpapi");
        let previous = old(&["Demo&!2", "second", "shared"]);
        fs::write(&source, &previous).unwrap();
        fs::write(t.0.join("history.json"), r#"["recent","shared"]"#).unwrap();
        let (mut a, msg) = Archive::upgrade(t.file(), sample).unwrap();
        assert_eq!(msg, "");
        assert_eq!(a.items, ["recent", "shared", "Demo&!2", "second"]);
        a.capture(Snapshot::Text("Demo&!2".into())).unwrap();
        assert_eq!(a.items, ["Demo&!2", "recent", "shared", "second"]);
        a.capture(Snapshot::Text("newest".into())).unwrap();
        let (mut b, _) = Archive::upgrade(t.file(), sample).unwrap();
        assert_eq!(b.items, ["newest", "Demo&!2", "recent", "shared", "second"]);
        b.clear(b.revision).unwrap();
        assert!(
            Archive::upgrade(t.file(), sample)
                .unwrap()
                .0
                .items
                .is_empty()
        );
        assert_eq!(fs::read(source).unwrap(), previous);
    }
    #[test]
    fn legacy_bad_data_left_intact_and_regular_text_usable() {
        let t = Temp::make();
        let file = t.0.join("passwords.dpapi");
        fs::write(&file, b"damaged test input").unwrap();
        let (mut a, warning) = Archive::upgrade(t.file(), sample).unwrap();
        assert!(!warning.is_empty());
        a.capture(Snapshot::Text("ordinary text".into())).unwrap();
        assert_eq!(Archive::open(t.file()).unwrap().items, ["ordinary text"]);
        assert_eq!(fs::read(&file).unwrap(), b"damaged test input");
    }
    #[test]
    fn v6_damaged_file_never_rolls_back_to_stale_entries() {
        let t = Temp::make();
        fs::write(t.0.join("history.json"), r#"["old text"]"#).unwrap();
        fs::write(t.file(), b"bad data").unwrap();
        assert!(Archive::upgrade(t.file(), sample).is_err());
        assert_eq!(fs::read(t.file()).unwrap(), b"bad data");
    }
    #[test]
    fn duplicates_move_to_front_without_dropping_older_entries() {
        let mut list = vec!["synthetic!&".into()];
        for i in 0..300 {
            add_item(&mut list, format!("ordinary {i}").into());
        }
        assert_eq!(list.len(), 301);
        add_item(&mut list, "synthetic!&".into());
        assert_eq!(list.len(), 301);
        assert_eq!(list[0], "synthetic!&");
        assert_eq!(list[300], "ordinary 0");
    }
    #[test]
    fn wrapping_does_not_bisect_surrogates() {
        let text: Vec<u16> = "A🦀🦋猫".encode_utf16().collect();
        for fit in 0..=text.len() + 1 {
            let n = line_break(&text, fit);
            assert!(n <= fit && n <= text.len());
            assert!(String::from_utf16(&text[..n]).is_ok());
            assert!(String::from_utf16(&text[n..]).is_ok());
        }
    }
    #[test]
    fn no_hidden_controls_in_the_header() {
        assert_eq!(target(233, 22, false, 0, 5, 0), None);
        assert!(!resume_at(233, 22, false, false));
        assert!(resume_at(233, 22, true, false));
        assert!(!resume_at(233, 22, true, true));
        assert_eq!(target(325, 22, false, 0, 5, 0), Some(Target::More));
        assert_eq!(
            target(220, FIRST + 20, false, 0, 2, 1),
            Some(Target::Entry(0, 1))
        );
    }
    #[test]
    fn malformed_unicode_cannot_be_silently_changed() {
        assert!(clipboard_text(&[0x00, 0xdc, 0x00, 0x00]).is_err());
        assert_eq!(clipboard_text(&[65, 0, 0, 0, 66, 0]).unwrap(), "A");
    }
    #[cfg(windows)]
    #[test]
    fn protected_index_roundtrip() {
        let t = Temp::make();
        let message = "synthetic sample in a local file";
        store(&t.file(), &[Entry::from(message)]).unwrap();
        let file = fs::read(t.file()).unwrap();
        assert!(!file.windows(message.len()).any(|b| b == message.as_bytes()));
        assert_eq!(load_history(&t.file()).unwrap(), [message]);
    }
}

#[cfg(test)]
mod current_tests {
    use super::*;
    fn ready(value: &str) -> LiveView {
        let mut view = LiveView::default();
        view.request(12);
        assert!(view.may_read(12, true));
        view.present(12, true, value.into(), &[]);
        view
    }
    #[test]
    fn excluded_copy_stays_out_of_listener_until_deliberate_selection() {
        let zero = 0u32.to_le_bytes();
        assert!(!history_permitted(&zero));
        assert!(history_permitted(&1u32.to_le_bytes()));
        let mut saved = vec![Entry::from("previous")];
        let original = "   Demo🧪&! ㊗   ";
        let mut view = ready(original);
        assert_eq!(view.count(saved.len()), 2);
        assert_eq!(view.at(0, 1), Target::Current(12));
        assert_eq!(view.at(1, 1), Target::Entry(0, 1));
        assert_eq!(saved, ["previous"]);
        assert_eq!(display_text(&view.row.as_ref().unwrap().text), original);
        let text = view.selection(12, 12, true).unwrap();
        add_item(&mut saved, Entry::from(text));
        view.reset();
        assert_eq!(saved, [original, "previous"]);
        assert_eq!(view.at(0, 2), Target::Entry(0, 2));
        add_item(&mut saved, Entry::from("most recent"));
        assert_eq!(saved, ["most recent", original, "previous"]);
    }
    #[test]
    fn launch_close_and_background_do_not_receive_a_live_copy() {
        let mut live = LiveView::default();
        assert!(!live.may_read(12, true));
        live.request(12);
        assert!(!live.may_read(12, false));
        live.present(12, false, "dummy".into(), &[]);
        assert!(live.row.is_none());
        let mut live = ready("demo");
        live.reset();
        assert!(live.row.is_none() && live.pending.is_none());
        assert!(live.selection(12, 12, true).is_none());
    }
    #[test]
    fn replaced_or_cleared_copy_cannot_be_saved() {
        let mut live = ready("sample");
        assert!(live.selection(12, 13, true).is_none());
        assert!(live.selection(12, 12, false).is_none());
        assert!(live.selection(13, 12, true).is_none());
        assert!(!live.changed(12));
        assert!(live.changed(13));
        assert_eq!(live.count(2), 2);
        assert!(live.row.is_none());
    }
    #[test]
    fn pending_read_is_scoped_to_one_copy_and_retries_stop() {
        let mut live = LiveView::default();
        live.request(10);
        for _ in 0..6 {
            assert!(live.retry().is_some());
        }
        assert!(live.retry().is_none());
        assert!(!live.may_read(10, true));
        live.request(15);
        assert!(!live.may_read(16, true));
        live.present(16, true, "other copy".into(), &[]);
        assert!(live.row.is_none());
        live.request(0);
        assert!(!live.may_read(0, true));
    }
    #[test]
    fn duplicate_and_empty_preview_do_not_shift_saved_rows() {
        let mut live = LiveView::default();
        let saved = vec![Entry::from("existing")];
        for text in ["", "existing"] {
            live.request(10);
            live.present(10, true, text.into(), &saved);
            assert_eq!(live.count(1), 1);
            assert_eq!(live.at(0, 3), Target::Entry(0, 3));
        }
    }
    #[test]
    fn mouse_and_keyboard_match_for_every_row_with_live_text() {
        let live = ready("sample");
        let n = live.count(500);
        for index in 0..n {
            let (selected, first) = selected_range(index, 0, n);
            let y = FIRST + (selected - first) as i32 * STEP + 20;
            let Some(Target::Entry(hit, rev)) = target(55, y, false, first, n, 8) else {
                panic!()
            };
            assert_eq!(live.at(hit, rev), live.at(selected, 8));
            if index == 0 {
                assert_eq!(live.at(hit, rev), Target::Current(12))
            } else {
                assert_eq!(live.at(hit, rev), Target::Entry(index - 1, 8))
            }
        }
    }
}

#[cfg(test)]
mod limits_tests {
    use super::*;
    use serde_json::{Value, json};
    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            use std::sync::atomic::{AtomicUsize, Ordering};
            static N: AtomicUsize = AtomicUsize::new(0);
            let root = std::env::temp_dir().join(format!(
                "pc-limit-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&root).unwrap();
            Self(root)
        }
        fn path(&self) -> PathBuf {
            self.0.join("history.dpapi")
        }
        fn older(&self, rows: &[Value]) {
            let mut bytes = Sensitive(serde_json::to_vec(rows).unwrap());
            #[cfg(windows)]
            let protected = win::seal_data(&mut bytes.0).unwrap();
            #[cfg(not(windows))]
            let protected = Sensitive(std::mem::take(&mut bytes.0));
            write_index(&self.path(), &protected.0).unwrap();
        }
        fn disk(&self) -> Vec<Value> {
            if vault::encrypted(&self.path()).unwrap() {
                return vault::Vault::load(&self.path())
                    .unwrap()
                    .1
                    .iter()
                    .map(archive::as_value)
                    .collect();
            }
            let bytes = fs::read(self.path()).unwrap();
            let mut payload = bytes.strip_prefix(INDEX_HEADER).unwrap().to_vec();
            serde_json::from_slice(&open_index(&mut payload).unwrap().0).unwrap()
        }
        fn image(&self, color: u8) -> (u64, Value) {
            let img = RgbaImage::from_pixel(8, 9, image::Rgba([color, 35, 42, 255]));
            let png = encode_png(&img).unwrap();
            let key = fingerprint(&png);
            fs::create_dir_all(img_dir(&self.path())).unwrap();
            fs::write(img_path(&self.path(), key, false), png).unwrap();
            fs::write(
                img_path(&self.path(), key, true),
                encode_png(&make_thumb(&img)).unwrap(),
            )
            .unwrap();
            (key, json!({"image":key,"width":8,"height":9}))
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn thousands_of_copies_survive_restart_and_search_with_no_expiration() {
        let t = Temp::new();
        let mut a = Archive::open(t.path()).unwrap();
        a.capture(Snapshot::Text("Unique 🥝 keyword from winter".into()))
            .unwrap();
        for i in 0..4096 {
            a.capture(Snapshot::Text(format!("Sample {i}"))).unwrap();
        }
        drop(a);
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(86400 * 200);
        fs::OpenOptions::new()
            .write(true)
            .open(t.path())
            .unwrap()
            .set_modified(old)
            .unwrap();
        let mut a = Archive::open(t.path()).unwrap();
        assert_eq!(a.items.len(), 4097);
        let live = LiveView::default();
        let mut query = search::Search::default();
        query.replace("KeYwOrD".into(), &a.items);
        assert_eq!(query.len(&live, a.items.len()), 1);
        let Some(Target::Entry(i, _)) = query.at(&live, a.items.len(), 0, 0) else {
            panic!()
        };
        assert_eq!(i, 4096);
        let Entry::Text(text) = &a.items[i] else {
            panic!()
        };
        assert_eq!(
            clipboard_text(&text_to_clipboard(text)).unwrap(),
            "Unique 🥝 keyword from winter"
        );
        a.capture(Snapshot::Text(text.to_string())).unwrap();
        drop(a);
        let mut a = Archive::open(t.path()).unwrap();
        assert_eq!(a.items.len(), 4097);
        assert_eq!(a.items[0], "Unique 🥝 keyword from winter");
        a.clear(0).unwrap();
        assert!(Archive::open(t.path()).unwrap().items.is_empty());
    }
    #[test]
    fn incorrect_account_key_or_broken_record_never_resets_original() {
        for damage in [
            "UPDATE meta SET key=zeroblob(55)",
            "UPDATE clips SET data=zeroblob(55)",
        ] {
            let t = Temp::new();
            let mut a = Archive::open(t.path()).unwrap();
            a.capture(Snapshot::Text("Do not lose".into())).unwrap();
            drop(a);
            rusqlite::Connection::open(t.path())
                .unwrap()
                .execute(damage, [])
                .unwrap();
            let before = fs::read(t.path()).unwrap();
            let (mut recovery, _) = load_for_launch(&t.0, open_index, |_| {});
            assert_eq!(recovery.storage, Storage::Recovery);
            recovery
                .capture(Snapshot::Text("Temporary sample".into()))
                .unwrap();
            assert_eq!(fs::read(t.path()).unwrap(), before);
        }
    }
    #[test]
    fn incomplete_legacy_images_are_preserved_for_recovery() {
        let t = Temp::new();
        let (key, value) = t.image(25);
        t.older(&[json!("Keep me"), value]);
        let before = fs::read(t.path()).unwrap();
        fs::write(img_path(&t.path(), key, false), b"damaged").unwrap();
        assert!(Archive::open(t.path()).is_err());
        assert_eq!(fs::read(t.path()).unwrap(), before);
        assert_eq!(
            fs::read(img_path(&t.path(), key, false)).unwrap(),
            b"damaged"
        );
        assert!(img_path(&t.path(), key, true).exists());
    }
    fn rows(n: usize) -> Vec<Value> {
        (0..n).rev().map(|i| json!(format!("item {i}"))).collect()
    }
    #[test]
    fn window_name_and_tray_tip_have_no_extra_text() {
        assert_eq!(NAME, "Private Clipboard");
        let tip = tray_tooltip();
        let end = tip.iter().position(|u| *u == 0).unwrap();
        assert_eq!(String::from_utf16(&tip[..end]).unwrap(), NAME);
        assert!(tip[end..].iter().all(|c| *c == 0));
    }
    #[test]
    fn upgrade_hundred_entries_rewrites_file_before_first_new_copy() {
        let t = Temp::new();
        let prior = rows(100);
        t.older(&prior);
        let (a, _) = Archive::upgrade(t.path(), open_index).unwrap();
        assert_eq!(a.items.len(), 100);
        assert_eq!(a.items[0], "item 99");
        assert_eq!(a.items[29], "item 70");
        assert_eq!(t.disk(), prior);
        assert_eq!(Archive::open(t.path()).unwrap().items, a.items);
    }
    #[test]
    fn all_legacy_images_migrate_before_plaintext_cleanup() {
        let t = Temp::new();
        let (keep, first) = t.image(25);
        let (gone, old) = t.image(55);
        let mut data = rows(29);
        data.insert(0, first.clone());
        data.extend([old, first]);
        t.older(&data);
        let other = img_dir(&t.path()).join("notes.txt");
        fs::write(&other, b"untouched").unwrap();
        Archive::open(t.path()).unwrap();
        assert_eq!(t.disk(), data);
        for thumb in [false, true] {
            assert!(!img_path(&t.path(), gone, thumb).exists());
            assert!(!img_path(&t.path(), keep, thumb).exists());
        }
        assert_eq!(fs::read(other).unwrap(), b"untouched");
    }
    #[test]
    fn failed_upgrade_leaves_older_index_and_images_in_place() {
        let t = Temp::new();
        let (key, pic) = t.image(10);
        let mut prior = rows(30);
        prior.push(pic);
        t.older(&prior);
        fs::create_dir(t.path().with_extension("tray.tmp")).unwrap();
        assert!(Archive::open(t.path()).is_err());
        assert_eq!(t.disk(), prior);
        for thumb in [false, true] {
            assert!(img_path(&t.path(), key, thumb).exists());
        }
    }
    #[test]
    fn malformed_overflow_cannot_trigger_destructive_upgrade() {
        let t = Temp::new();
        let mut prior = rows(30);
        prior.push(json!({"image":"bad"}));
        t.older(&prior);
        assert!(Archive::open(t.path()).is_err());
        assert_eq!(t.disk(), prior);
    }
    #[test]
    fn thirty_first_copy_retains_oldest_and_duplicate_moves() {
        let t = Temp::new();
        let mut a = Archive::open(t.path()).unwrap();
        for i in 0..30 {
            a.capture(Snapshot::Text(format!("item {i}"))).unwrap();
        }
        assert_eq!(t.disk().len(), 30);
        a.capture(Snapshot::Text("item 11".into())).unwrap();
        assert_eq!(a.items[0], "item 11");
        assert_eq!(t.disk().len(), 30);
        a.capture(Snapshot::Text("item 30".into())).unwrap();
        let on_disk = t.disk();
        assert_eq!(on_disk.len(), 31);
        assert_eq!(on_disk[0], "item 30");
        assert_eq!(on_disk[1], "item 11");
        assert!(on_disk.contains(&json!("item 0")));
        assert_eq!(Archive::open(t.path()).unwrap().items, a.items);
    }
    #[test]
    fn unsaved_preview_does_not_count_or_evict_until_selected() {
        let t = Temp::new();
        let original = rows(30);
        t.older(&original);
        let mut a = Archive::open(t.path()).unwrap();
        let mut live = LiveView::default();
        live.request(3);
        live.present(3, true, "new sample".into(), &a.items);
        assert_eq!(t.disk(), original);
        let text = live.selection(3, 3, true).unwrap();
        a.capture(Snapshot::Text(text)).unwrap();
        assert_eq!(t.disk().len(), 31);
        assert_eq!(t.disk()[0], "new sample");
    }

    #[test]
    fn old_reader_reproduces_reported_dialog_but_new_launch_preserves_both_types() {
        // Legacy text-only loader from the 0.2 build.
        fn load_history(path: &Path) -> Result<Vec<String>, String> {
            let mut items: Vec<String> = match fs::read(path) {
                Ok(data) => serde_json::from_slice(&data)
                    .map_err(|_| "Can't read history.json. Your file was left unchanged.")?,
                Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
                Err(e) => return Err(e.to_string()),
            };
            items.truncate(30);
            Ok(items)
        }

        let t = Temp::new();
        let file = t.0.join("history.json");
        fs::write(&file, br#"["sample"]"#).unwrap();
        assert_eq!(load_history(&file).unwrap(), ["sample"]);
        let (key, pic) = t.image(10);
        let raw = serde_json::to_vec(&json!(["sample", pic])).unwrap();
        fs::write(&file, &raw).unwrap();
        assert_eq!(
            load_history(&file).unwrap_err(),
            "Can't read history.json. Your file was left unchanged."
        );
        let (a, n) = load_for_launch(&t.0, open_index, |_| panic!());
        assert_eq!(n, "");
        assert_eq!(a.storage, Storage::Primary);
        assert_eq!(a.items[0], "sample");
        assert_eq!(a.items[1].key(), Some(key));
        assert!(!file.exists());
        assert!(t.0.join("history.legacy.dpapi").exists());
        assert_eq!(t.disk(), vec![json!("sample"), pic]);
    }
    #[test]
    fn windows_utf8_bom_is_supported_on_upgrade() {
        let t = Temp::new();
        fs::write(t.0.join("history.json"), b"\xef\xbb\xbf[\"text\"]").unwrap();
        let (a, _) = load_for_launch(&t.0, open_index, |_| panic!());
        assert_eq!(a.items[0], "text");
        assert_eq!(a.storage, Storage::Primary);
    }
    #[test]
    fn transient_read_failure_recovers_before_fallback() {
        let t = Temp::new();
        t.older(&rows(3));
        let raw = fs::read(t.path()).unwrap();
        fs::write(t.path(), b"partial").unwrap();
        let mut retries = vec![];
        let (a, _) = load_for_launch(&t.0, open_index, |ms| {
            retries.push(ms);
            if retries.len() == 2 {
                fs::write(t.path(), &raw).unwrap();
            }
        });
        assert_eq!(retries, [80, 240]);
        assert_eq!(a.storage, Storage::Primary);
        assert_eq!(a.items.len(), 3);
        assert!(!t.0.join("Recovery").exists());
    }
    #[test]
    fn broken_json_supports_unlimited_new_items_and_reopen_without_overwrite() {
        let t = Temp::new();
        let file = t.0.join("history.json");
        fs::write(&file, b"[truncated").unwrap();
        let mut waits = vec![];
        let (mut a, msg) = load_for_launch(&t.0, open_index, |ms| waits.push(ms));
        assert_eq!(waits, [80, 240, 480]);
        assert_eq!(a.storage, Storage::Recovery);
        assert!(!msg.is_empty());
        for n in 0..33 {
            a.capture(Snapshot::Text(format!("test {n}"))).unwrap();
        }
        let (reopened, _) = load_for_launch(&t.0, open_index, |_| {});
        assert_eq!(reopened.items.len(), 33);
        assert_eq!(reopened.items[0], "test 32");
        assert_eq!(reopened.items[29], "test 3");
        assert_eq!(fs::read(&file).unwrap(), b"[truncated");
        assert!(!t.path().exists());
    }
    #[test]
    fn recovery_clear_cannot_touch_primary_images_or_broken_index() {
        let t = Temp::new();
        let (key, _) = t.image(48);
        let png = fs::read(img_path(&t.path(), key, false)).unwrap();
        fs::write(t.path(), b"invalid").unwrap();
        fs::write(t.0.join("history.json"), br#"["stale"]"#).unwrap();
        let (mut a, _) = load_for_launch(&t.0, open_index, |_| {});
        assert_eq!(a.storage, Storage::Recovery);
        assert!(a.items.is_empty());
        a.capture(Snapshot::Encoded(png.clone())).unwrap();
        assert_eq!(a.items[0].key(), Some(key));
        a.clear(a.revision).unwrap();
        assert!(!img_path(&a.path, key, false).exists());
        assert_eq!(fs::read(img_path(&t.path(), key, false)).unwrap(), png);
        assert!(img_path(&t.path(), key, true).exists());
        assert_eq!(fs::read(t.path()).unwrap(), b"invalid");
    }
    #[test]
    fn healthy_index_beats_bad_json_and_keeps_recovery_separate() {
        let t = Temp::new();
        fs::write(t.0.join("history.json"), b"invalid").unwrap();
        let (mut a, _) = load_for_launch(&t.0, open_index, |_| {});
        a.capture(Snapshot::Text("temp".into())).unwrap();
        let saved = fs::read(&a.path).unwrap();
        t.older(&rows(2));
        let (b, _) = load_for_launch(&t.0, open_index, |_| panic!());
        assert_eq!(b.storage, Storage::Primary);
        assert_eq!(b.items.len(), 2);
        assert_eq!(fs::read(&a.path).unwrap(), saved);
    }
    #[test]
    fn both_indexes_unreadable_allows_text_session_without_writes() {
        let t = Temp::new();
        let other = t.0.join("Recovery/history.dpapi");
        fs::create_dir_all(other.parent().unwrap()).unwrap();
        for f in [t.path(), other.clone()] {
            fs::write(f, b"invalid").unwrap();
        }
        let (mut a, _) = load_for_launch(&t.0, open_index, |_| {});
        assert_eq!(a.storage, Storage::Memory);
        a.capture(Snapshot::Text("session".into())).unwrap();
        assert_eq!(a.items[0], "session");
        assert!(a.capture(Snapshot::Encoded(vec![])).is_err());
        a.clear(a.revision).unwrap();
        for f in [t.path(), other] {
            assert_eq!(fs::read(f).unwrap(), b"invalid");
        }
    }
    #[test]
    fn upgrades_do_not_opt_existing_users_into_network_checks() {
        let dir = Temp::new();
        let path = dir.0.join("preferences.json");
        fs::write(&path, br#"{"paused":true,"win_v":false}"#).unwrap();
        let (mut prefs, ok) = launch_preferences(&dir.0);
        assert!(ok && prefs.paused && !prefs.win_v && !prefs.updates.daily);
        prefs.updates = updates::Schedule {
            daily: true,
            last: 1780000000,
            notified: updates::Version::parse("1.0.0"),
        };
        prefs.save(&dir.0).unwrap();
        assert_eq!(launch_preferences(&dir.0), (prefs, true));
        prefs.updates.daily = false;
        prefs.save(&dir.0).unwrap();
        assert!(!launch_preferences(&dir.0).0.updates.due(1800000000));
        fs::write(&path, br#"{"win_v":false,"updates":{"daily":true}}"#).unwrap();
        assert!(!launch_preferences(&dir.0).0.updates.daily);
    }
    #[test]
    fn preferences_are_not_replaced_at_launch_and_win_v_opt_out_survives() {
        let t = Temp::new();
        let path = t.0.join("preferences.json");
        fs::write(&path, b"bad").unwrap();
        let (p, ok) = launch_preferences(&t.0);
        assert!(!ok && p.paused && p.win_v);
        assert_eq!(fs::read(&path).unwrap(), b"bad");
        fs::write(&path, br#"{"win_v":false}"#).unwrap();
        let (p, ok) = launch_preferences(&t.0);
        assert!(!ok && p.paused && !p.win_v);
        p.save(&t.0).unwrap();
        assert_eq!(launch_preferences(&t.0), (p, true));
    }
    #[test]
    fn moved_exe_offers_sign_in_fix_only_on_manual_launch() {
        let exe = r"C:\Apps\Private Clipboard\clipboard_tray.exe";
        assert_eq!(
            classify_command(
                r#""c:\apps\Private Clipboard\CLIPBOARD_TRAY.exe" --tray"#,
                exe
            ),
            SignIn::Here
        );
        let moved = classify_command(r#""C:\Old\clipboard_tray.exe" --tray"#, exe);
        assert_eq!(moved, SignIn::Elsewhere);
        assert!(moved.offer_repair(false));
        assert!(!moved.offer_repair(true));
        assert_eq!(moved.label(), "Fix");
    }
    #[test]
    fn disabled_or_unrecognized_startup_does_not_prompt() {
        for cmd in [
            "",
            r#""C:\bin\other.exe" --tray"#,
            r#""C:\old\clipboard_tray.exe" --extra --tray"#,
        ] {
            let s = classify_command(cmd, "new");
            assert!(matches!(s, SignIn::Unknown | SignIn::Off));
            assert!(!s.offer_repair(false));
        }
    }
    #[test]
    fn wake_unlock_and_explorer_restart_are_distinct_from_lock_and_suspend() {
        for (msg, w) in [(0x218, 6), (0x218, 7), (0x218, 18), (0x2b1, 8), (0xc121, 0)] {
            assert!(shell_resumed(msg, w, 0xc121));
        }
        for (msg, w) in [(0x218, 4), (0x2b1, 7), (0xc123, 0), (0, 0)] {
            assert!(!shell_resumed(msg, w, 0xc121));
        }
        assert!(!shell_resumed(0, 0, 0));
    }
    #[test]
    fn retry_after_resume_replaces_stale_binding_only_once() {
        let mut slot = Some(1);
        assert!(renew_binding(
            &mut slot,
            true,
            true,
            |id| assert_eq!(id, 1),
            || None
        ));
        assert!(slot.is_none());
        assert!(!renew_binding(
            &mut slot,
            true,
            false,
            |_| panic!(),
            || Some(2)
        ));
        assert!(!renew_binding(
            &mut slot,
            true,
            false,
            |_| panic!(),
            || panic!()
        ));
        assert_eq!(slot, Some(2));
    }
    #[test]
    fn no_shortcut_reactivation_after_opt_out() {
        let mut slot = Some(1);
        assert!(!renew_binding(
            &mut slot,
            false,
            true,
            |id| assert_eq!(id, 1),
            || panic!()
        ));
        assert!(slot.is_none());
        assert!(!renew_binding(
            &mut slot,
            false,
            false,
            |_| panic!(),
            || panic!()
        ));
    }
}
