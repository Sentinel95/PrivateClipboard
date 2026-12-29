use super::*;
use std::path::PathBuf;
// A synthetic v0.8.0 Store with 29 sample strings and a PNG, saved with key() below.
const OLD: &[u8] = include_bytes!("../tests/fixtures/mac080.sealed");
const IMAGE: &[u8] = include_bytes!("../tests/fixtures/pixel.png");
fn key() -> Key {
    Zeroizing::new([73; 32])
}
struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.0.parent().unwrap());
    }
}
fn temp() -> Temp {
    let mut id = [0; 8];
    getrandom::getrandom(&mut id).unwrap();
    let dir = std::env::temp_dir().join(format!("pc-test-{:x}", u64::from_le_bytes(id)));
    fs::create_dir(&dir).unwrap();
    Temp(dir.join("History.sealed"))
}
fn start(p: &Temp) -> Store {
    Store::start(&p.0, key()).unwrap()
}
#[test]
fn imports_080_in_original_order() {
    let p = temp();
    fs::write(&p.0, OLD).unwrap();
    for _ in 0..2 {
        let mut s = start(&p);
        assert_eq!(s.entries.len(), 30);
        assert!(s.image_cache.is_none());
        assert_eq!(s.get(0).unwrap(), IMAGE);
        for i in 1..30 {
            assert_eq!(
                s.get(i).unwrap(),
                format!("Sample {:02} · Manila 🌅", 29 - i).as_bytes()
            );
        }
    }
    assert!(fs::read(&p.0).unwrap().starts_with(b"SQLite format 3\0"));
    assert_eq!(fs::read_dir(p.0.parent().unwrap()).unwrap().count(), 1);
}
#[test]
fn legacy_wrong_key_and_damage_leave_file_untouched() {
    let p = temp();
    fs::write(&p.0, OLD).unwrap();
    assert!(Store::start(&p.0, Zeroizing::new([0; 32])).is_err());
    assert_eq!(fs::read(&p.0).unwrap(), OLD);
    for bytes in [&b"broken"[..], &OLD[..22], &OLD[..OLD.len() - 1], &[]] {
        fs::write(&p.0, bytes).unwrap();
        assert!(Store::start(&p.0, key()).is_err());
        assert_eq!(fs::read(&p.0).unwrap(), bytes);
    }
}
#[test]
fn malformed_legacy_entries_rejected() {
    for raw in [
        &[1, 0, 2, 0, 0, 0, 9][..],
        &[31],
        &[0, 0],
        &[1, 4, 1, 0, 0, 0, 4],
        &[1, 0, 255, 255, 255, 255],
    ] {
        assert!(legacy::parse(raw).is_err())
    }
    assert!(legacy::parse(&[0]).unwrap().is_empty());
}
#[test]
fn thousands_of_clips_survive_reopen_and_age() {
    let p = temp();
    let mut s = start(&p);
    s.put(false, "First clipboard ✈".as_bytes()).unwrap();
    for i in 0..4096 {
        assert!(s.put(false, format!("row {i}").as_bytes()).unwrap())
    }
    drop(s);
    File::open(&p.0)
        .unwrap()
        .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(200 * 86400))
        .unwrap();
    let mut s = start(&p);
    assert_eq!(s.entries.len(), 4097);
    assert_eq!(s.get(4096).unwrap(), "First clipboard ✈".as_bytes());
    assert!(s.put(false, "First clipboard ✈".as_bytes()).unwrap());
    drop(s);
    let mut s = start(&p);
    assert_eq!(s.entries.len(), 4097);
    assert_eq!(s.get(0).unwrap(), "First clipboard ✈".as_bytes());
}
#[test]
fn images_survive_128_mib_without_eager_decode() {
    let p = temp();
    let mut s = start(&p);
    let mut bytes = vec![1; 5 * M];
    bytes[..IMAGE.len()].copy_from_slice(IMAGE);
    for i in 0..27 {
        bytes[5 * M - 1] = i;
        assert!(s.put(true, &bytes).unwrap())
    }
    assert!(fs::metadata(&p.0).unwrap().len() > 128 * 1024 * 1024);
    drop(s);
    let mut s = start(&p);
    assert_eq!(s.entries.len(), 27);
    assert!(s.image_cache.is_none());
    assert!(s
        .entries
        .iter()
        .all(|e| e.value.len() == 32 && e.memory_image.is_none()));
    for i in 0..27 {
        bytes[5 * M - 1] = (26 - i) as u8;
        assert_eq!(s.get(i).unwrap(), bytes)
    }
    s.clear().unwrap();
    assert!(s.image_cache.is_none());
    drop(s);
    assert!(fs::metadata(&p.0).unwrap().len() < 1024 * 1024);
    assert!(start(&p).entries.is_empty());
}
#[test]
fn duplicate_text_and_image_promote_once() {
    let p = temp();
    let mut s = start(&p);
    for _ in 0..5 {
        assert!(s.put(true, IMAGE).unwrap());
        assert!(!s.put(true, IMAGE).unwrap());
        assert!(s.put(false, b"abc").unwrap());
        assert!(!s.put(false, b"abc").unwrap());
    }
    drop(s);
    let mut s = start(&p);
    assert_eq!(s.entries.len(), 2);
    assert_eq!(s.get(1).unwrap(), IMAGE);
    assert_eq!(s.get(0).unwrap(), b"abc");
}
#[test]
fn per_item_bounds_and_unicode() {
    let mut s = Store::default();
    for bad in [&[][..], b"\xff", &vec![1; 2 * M + 1]] {
        assert!(!s.put(false, bad).unwrap())
    }
    assert!(!s.put(true, b"not png").unwrap());
    assert!(s.put(false, &vec![b'A'; 2 * M]).unwrap());
    let mut too_big = vec![0; 48 * M + 1];
    too_big[..8].copy_from_slice(PNG);
    assert!(!s.put(true, &too_big).unwrap());
    assert!(s.put(false, "🌇\n東京\0Manila".as_bytes()).unwrap());
    assert_eq!(s.get(0).unwrap(), "🌇\n東京\0Manila".as_bytes());
}
#[test]
fn encrypted_and_private() {
    let p = temp();
    let mut s = start(&p);
    s.put(false, b"private test phrase").unwrap();
    s.put(true, IMAGE).unwrap();
    drop(s);
    let b = fs::read(&p.0).unwrap();
    for needle in [IMAGE, b"private test phrase", PNG] {
        assert!(!b.windows(needle.len()).any(|s| s == needle))
    }
    assert_eq!(
        fs::metadata(&p.0).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert!(Store::start(&p.0, Zeroizing::new([0; 32])).is_err());
    assert_eq!(b, fs::read(&p.0).unwrap());
}
#[test]
fn authenticated_fields_reject_wrong_id_type_or_truncation() {
    let b = seal(&key(), 1, b'T', b"example").unwrap();
    assert_ne!(b, seal(&key(), 1, b'T', b"example").unwrap());
    assert!(open(&key(), 2, b'T', &b).is_err());
    assert!(open(&key(), 1, b'I', &b).is_err());
    for n in 0..b.len() {
        assert!(open(&key(), 1, b'T', &b[..n]).is_err());
    }
}
#[test]
fn corrupted_row_preserved() {
    let p = temp();
    let mut s = start(&p);
    s.put(false, b"sample").unwrap();
    s.vault
        .as_ref()
        .unwrap()
        .conn
        .execute("UPDATE clips SET value=zeroblob(46)", [])
        .unwrap();
    drop(s);
    let b = fs::read(&p.0).unwrap();
    assert!(Store::start(&p.0, key()).is_err());
    assert_eq!(b, fs::read(&p.0).unwrap());
}
#[test]
fn corrupted_image_does_not_block_other_records() {
    let p = temp();
    let mut s = start(&p);
    s.put(false, b"readable").unwrap();
    s.put(true, IMAGE).unwrap();
    s.vault
        .as_ref()
        .unwrap()
        .conn
        .execute(
            "UPDATE clips SET png=zeroblob(64) WHERE png IS NOT NULL",
            [],
        )
        .unwrap();
    drop(s);
    let mut s = start(&p);
    assert!(s.get(0).is_err());
    assert_eq!(s.get(1).unwrap(), b"readable");
}
#[test]
fn failure_keeps_ui_and_saved_records_in_sync() {
    let p = temp();
    let mut s = start(&p);
    s.put(false, b"keep").unwrap();
    s.vault
        .as_ref()
        .unwrap()
        .conn
        .execute_batch("PRAGMA query_only=ON")
        .unwrap();
    assert!(s.clear().is_err());
    assert!(s.remove(0).is_err());
    assert!(s.put(false, b"new").is_err());
    assert_eq!(s.get(0).unwrap(), b"keep");
    drop(s);
    assert_eq!(start(&p).get(0).unwrap(), b"keep");
}
#[test]
fn individual_delete_then_clear() {
    let p = temp();
    let mut s = start(&p);
    s.put(false, b"abc").unwrap();
    s.put(true, IMAGE).unwrap();
    assert!(!s.remove(2).unwrap());
    assert!(s.remove(1).unwrap());
    drop(s);
    let mut s = start(&p);
    assert_eq!(s.entries.len(), 1);
    assert_eq!(s.get(0).unwrap(), IMAGE);
    s.clear().unwrap();
    drop(s);
    let mut s = start(&p);
    assert!(s.entries.is_empty());
    s.put(false, b"fresh").unwrap();
    drop(s);
    assert_eq!(start(&p).get(0).unwrap(), b"fresh");
}
#[test]
fn memory_only_handles_images() {
    let mut s = Store::default();
    s.put(true, IMAGE).unwrap();
    assert_eq!(s.get(0).unwrap(), IMAGE);
    s.clear().unwrap();
    assert!(s.entries.is_empty());
}
