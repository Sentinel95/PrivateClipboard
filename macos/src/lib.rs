// The Cocoa client owns a Store on the main thread. The writer only sees
// immutable snapshots. Nothing from the pasteboard is sent over the network.
use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Nonce,
};
use std::{
    ffi::{c_char, CStr},
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
    thread::{self, JoinHandle},
};
use zeroize::Zeroizing;
const MAX: usize = 30;
const M: usize = 1024 * 1024;
const BUDGET: usize = 128 * M;
const MAGIC: &[u8] = b"PCMAC01\0";
type Key = Zeroizing<[u8; 32]>;
#[derive(Clone, PartialEq, Eq)]
struct Clip {
    image: bool,
    data: Arc<Zeroizing<Vec<u8>>>,
}
#[derive(Default, Clone, PartialEq, Eq)]
struct History(Vec<Clip>);
fn valid(image: bool, b: &[u8]) -> bool {
    if image {
        b.len() <= 48 * M && b.starts_with(b"\x89PNG\r\n\x1a\n")
    } else {
        !b.is_empty() && b.len() <= 2 * M && std::str::from_utf8(b).is_ok()
    }
}
impl History {
    fn put(&mut self, image: bool, b: &[u8]) -> bool {
        if !valid(image, b) {
            return false;
        }
        if let Some(i) = self
            .0
            .iter()
            .position(|c| c.image == image && c.data.as_slice() == b)
        {
            if i == 0 {
                return false;
            }
            self.0[..=i].rotate_right(1);
            return true;
        }
        self.0.insert(
            0,
            Clip {
                image,
                data: Arc::new(Zeroizing::new(b.to_vec())),
            },
        );
        self.0.truncate(MAX);
        self.trim(BUDGET);
        true
    }
    fn trim(&mut self, limit: usize) {
        let mut bytes = 0;
        self.0.retain(|c| {
            bytes += c.data.len();
            bytes <= limit
        })
    }
    fn encode(&self, key: &Key) -> Result<Vec<u8>, ()> {
        let mut raw = Zeroizing::new(Vec::with_capacity(
            1 + self.0.iter().map(|c| 5 + c.data.len()).sum::<usize>(),
        ));
        raw.push(self.0.len() as u8);
        for c in &self.0 {
            raw.push(c.image as u8);
            raw.extend((c.data.len() as u32).to_le_bytes());
            raw.extend_from_slice(&c.data);
        }
        let mut n = [0; 12];
        getrandom::getrandom(&mut n).map_err(|_| ())?;
        let mut out = MAGIC.to_vec();
        out.extend(n);
        out.extend(
            Aes256Gcm::new((&**key).into())
                .encrypt(Nonce::from_slice(&n), raw.as_slice())
                .map_err(|_| ())?,
        );
        Ok(out)
    }
    fn decode(file: &[u8], key: &Key) -> Option<Self> {
        if file.len() > BUDGET + 1024 {
            return None;
        }
        let bytes = file.strip_prefix(MAGIC)?;
        let (iv, ct) = bytes.split_at_checked(12)?;
        let plain = Zeroizing::new(
            Aes256Gcm::new((&**key).into())
                .decrypt(Nonce::from_slice(iv), ct)
                .ok()?,
        );
        Self::parse(&plain)
    }
    fn parse(raw: &[u8]) -> Option<Self> {
        let (&count, mut bytes) = raw.split_first()?;
        if count as usize > MAX {
            return None;
        }
        let mut list = Vec::new();
        let mut total = 0;
        for _ in 0..count {
            let (head, rest) = bytes.split_at_checked(5)?;
            let image = match head[0] {
                0 => false,
                1 => true,
                _ => return None,
            };
            let len = u32::from_le_bytes(head[1..].try_into().ok()?) as usize;
            let (data, rest) = rest.split_at_checked(len)?;
            total += len;
            if total > BUDGET || !valid(image, data) {
                return None;
            }
            list.push(Clip {
                image,
                data: Arc::new(Zeroizing::new(data.to_vec())),
            });
            bytes = rest;
        }
        bytes.is_empty().then_some(Self(list))
    }
}
fn load(path: &Path, key: &Key) -> io::Result<History> {
    let f = match File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(History::default()),
        Err(e) => return Err(e),
    };
    let mut bytes = Vec::new();
    f.take((BUDGET + 1025) as u64).read_to_end(&mut bytes)?;
    History::decode(&bytes, key).ok_or(io::ErrorKind::InvalidData.into())
}
fn save(path: &Path, key: &Key, h: &History) -> io::Result<()> {
    let tmp = path.with_extension("writing");
    if let Err(e) = fs::remove_file(&tmp) {
        if e.kind() != io::ErrorKind::NotFound {
            return Err(e);
        }
    }
    if h.0.is_empty() {
        return match fs::remove_file(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            r => r,
        };
    }
    let enc = h
        .encode(key)
        .map_err(|_| io::Error::other("encryption failed"))?;
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    f.write_all(&enc)?;
    f.sync_all()?;
    drop(f);
    fs::rename(tmp, path)
}
#[derive(Default)]
struct Queue {
    pending: Option<History>,
    stop: bool,
    error: bool,
}
type Shared = Arc<(Mutex<Queue>, Condvar)>;
struct Store {
    history: History,
    writer: Option<(Shared, JoinHandle<()>)>,
}
impl Store {
    fn start(path: PathBuf, key: Key) -> io::Result<Self> {
        let history = load(&path, &key)?;
        let queue = Shared::default();
        let q = queue.clone();
        let worker = thread::Builder::new()
            .name("Local save".into())
            .spawn(move || loop {
                let mut state = q.0.lock().unwrap();
                while !state.stop && state.pending.is_none() {
                    state = q.1.wait(state).unwrap()
                }
                let Some(snapshot) = state.pending.take() else {
                    break;
                };
                drop(state);
                let error = save(&path, &key, &snapshot).is_err();
                q.0.lock().unwrap().error = error;
            })?;
        Ok(Self {
            history,
            writer: Some((queue, worker)),
        })
    }
    fn changed(&self) {
        if let Some((q, _)) = &self.writer {
            q.0.lock().unwrap().pending = Some(self.history.clone());
            q.1.notify_one();
        }
    }
}
impl Drop for Store {
    fn drop(&mut self) {
        if let Some((q, j)) = self.writer.take() {
            q.0.lock().unwrap().stop = true;
            q.1.notify_one();
            let _ = j.join();
        }
    }
}
mod bridge {
    use super::*;
    // Caller provides valid pointers and lengths. pc_get borrows until next change.
    #[no_mangle]
    unsafe extern "C" fn pc_open(path: *const c_char, key: *const [u8; 32]) -> *mut Store {
        let writer = if path.is_null() || key.is_null() {
            None
        } else {
            let file = std::ffi::OsStr::from_bytes(CStr::from_ptr(path).to_bytes());
            Store::start(file.into(), Zeroizing::new(*key)).ok()
        };
        Box::into_raw(Box::new(writer.unwrap_or_else(|| Store {
            history: History::default(),
            writer: None,
        })))
    }
    #[no_mangle]
    unsafe extern "C" fn pc_close(s: *mut Store) {
        drop(Box::from_raw(s))
    }
    #[no_mangle]
    extern "C" fn pc_status(s: &Store) -> i32 {
        match &s.writer {
            None => 1,
            Some((q, _)) if q.0.lock().unwrap().error => 2,
            _ => 0,
        }
    }
    #[no_mangle]
    extern "C" fn pc_count(s: &Store) -> usize {
        s.history.0.len()
    }
    #[no_mangle]
    unsafe extern "C" fn pc_get(
        s: &Store,
        i: usize,
        size: &mut usize,
        image: &mut bool,
    ) -> *const u8 {
        let Some(c) = s.history.0.get(i) else {
            return std::ptr::null();
        };
        *size = c.data.len();
        *image = c.image;
        c.data.as_ptr()
    }
    #[no_mangle]
    unsafe extern "C" fn pc_put(s: &mut Store, image: bool, p: *const u8, len: usize) -> bool {
        if p.is_null() || len > 48 * M {
            return false;
        }
        let changed = s.history.put(image, std::slice::from_raw_parts(p, len));
        if changed {
            s.changed()
        }
        changed
    }
    #[no_mangle]
    extern "C" fn pc_clear(s: &mut Store) {
        s.history.0.clear();
        s.changed()
    }
    #[no_mangle]
    extern "C" fn pc_delete(s: &mut Store, i: usize) {
        if i < s.history.0.len() {
            s.history.0.remove(i);
            s.changed()
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn key() -> Key {
        Zeroizing::new([73; 32])
    }
    fn temp() -> PathBuf {
        let mut n = [0; 8];
        getrandom::getrandom(&mut n).unwrap();
        std::env::temp_dir().join(format!("pc-{:x}.sealed", u64::from_ne_bytes(n)))
    }
    fn sample() -> History {
        let mut h = History::default();
        h.put(false, "one 🪴\n  ".as_bytes());
        h.put(true, b"\x89PNG\r\n\x1a\nimage");
        h
    }
    #[test]
    fn mixed_limit() {
        let mut h = sample();
        for n in 1..=29 {
            assert!(h.put(false, n.to_string().as_bytes()))
        }
        assert_eq!(h.0.len(), 30);
        assert!(h.0[29].image);
        assert!(h.put(false, b"30"));
        assert!(!h.0[29].image);
        assert_eq!(h.0[29].data.as_slice(), b"1")
    }
    #[test]
    fn duplicate_moves_to_top() {
        let mut h = sample();
        assert!(h.put(false, "one 🪴\n  ".as_bytes()));
        assert_eq!(h.0.len(), 2);
        assert!(!h.0[0].image);
        assert!(!h.put(false, "one 🪴\n  ".as_bytes()))
    }
    #[test]
    fn bounds() {
        let mut h = History::default();
        for bad in [b"".as_slice(), b"\xff", &vec![b'x'; 2 * M + 1]] {
            assert!(!h.put(false, bad))
        }
        assert!(!h.put(true, b"text"));
        assert!(h.0.is_empty())
    }
    #[test]
    fn budget() {
        let mut h = sample();
        h.trim(15);
        assert_eq!(h.0.len(), 1);
        assert!(h.0[0].image)
    }
    #[test]
    fn roundtrip() {
        let h = sample();
        let enc = h.encode(&key()).unwrap();
        assert!(h == History::decode(&enc, &key()).unwrap());
        assert_ne!(enc, h.encode(&key()).unwrap());
        assert!(!enc.windows(5).any(|x| x == b"image"))
    }
    #[test]
    fn invalid_key_and_corruption() {
        let mut data = sample().encode(&key()).unwrap();
        assert!(History::decode(&data, &Zeroizing::new([0; 32])).is_none());
        for n in 0..data.len() {
            assert!(History::decode(&data[..n], &key()).is_none());
            data[n] ^= 1;
            assert!(History::decode(&data, &key()).is_none());
            data[n] ^= 1
        }
    }
    #[test]
    fn malformed() {
        for b in [
            &[1, 0, 2, 0, 0, 0, 9][..],
            &[31],
            &[0, 0],
            &[1, 4, 1, 0, 0, 0, 4],
            &[1, 0, 255, 255, 255, 255],
        ] {
            assert!(History::parse(b).is_none())
        }
    }
    #[test]
    fn atomic_and_private() {
        use std::os::unix::fs::PermissionsExt;
        let p = temp();
        let h = sample();
        save(&p, &key(), &h).unwrap();
        assert_eq!(
            fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(load(&p, &key()).unwrap() == h);
        save(&p, &key(), &History::default()).unwrap();
        assert!(!p.exists())
    }
    #[test]
    fn preserve_unreadable() {
        let p = temp();
        fs::write(&p, b"broken").unwrap();
        assert!(Store::start(p.clone(), key()).is_err());
        assert_eq!(fs::read(&p).unwrap(), b"broken");
        fs::remove_file(&p).unwrap()
    }
    #[test]
    fn rapid_changes_then_quit() {
        let p = temp();
        let mut s = Store::start(p.clone(), key()).unwrap();
        for i in 0..100 {
            s.history.put(false, i.to_string().as_bytes());
            s.changed()
        }
        drop(s);
        let mut s = Store::start(p.clone(), key()).unwrap();
        assert_eq!(s.history.0.len(), 30);
        assert_eq!(s.history.0[0].data.as_slice(), b"99");
        assert_eq!(s.history.0[29].data.as_slice(), b"70");
        s.history.0.clear();
        s.changed();
        drop(s);
        assert!(!p.exists())
    }
}
