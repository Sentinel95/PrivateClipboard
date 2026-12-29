// The AppKit controller confines each Store and its SQLite connection to the main thread.
use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Nonce,
};
use rusqlite::{params, Connection, OpenFlags};
use sha2::{Digest, Sha256};
use std::{
    ffi::{c_char, CStr},
    fs::{self, File, OpenOptions},
    io::{self, Read},
    os::unix::{
        ffi::OsStrExt,
        fs::{OpenOptionsExt, PermissionsExt},
    },
    path::Path,
};
use zeroize::Zeroizing;
const M: usize = 1024 * 1024;
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
type Key = Zeroizing<[u8; 32]>;
type Bytes = Zeroizing<Vec<u8>>;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn valid(image: bool, b: &[u8]) -> bool {
    if image {
        b.len() <= 48 * M && b.starts_with(PNG)
    } else {
        !b.is_empty() && b.len() <= 2 * M && std::str::from_utf8(b).is_ok()
    }
}

// The record ID and field name separate ciphertexts for text, image digests and PNGs.
fn aad(id: i64, kind: u8) -> [u8; 9] {
    let mut a = [kind; 9];
    a[..8].copy_from_slice(&id.to_le_bytes());
    a
}
fn seal(key: &Key, id: i64, kind: u8, b: &[u8]) -> Result<Vec<u8>> {
    let mut iv = [0u8; 12];
    getrandom::getrandom(&mut iv).map_err(|_| "randomness unavailable")?;
    let mut out = Vec::with_capacity(28 + b.len());
    out.extend(iv);
    out.extend(
        Aes256Gcm::new((&**key).into())
            .encrypt(
                Nonce::from_slice(&iv),
                Payload {
                    msg: b,
                    aad: &aad(id, kind),
                },
            )
            .map_err(|_| "encryption failed")?,
    );
    Ok(out)
}
fn open(key: &Key, id: i64, kind: u8, b: &[u8]) -> Result<Bytes> {
    let (iv, ct) = b.split_at_checked(12).ok_or("short record")?;
    Ok(Zeroizing::new(
        Aes256Gcm::new((&**key).into())
            .decrypt(
                Nonce::from_slice(iv),
                Payload {
                    msg: ct,
                    aad: &aad(id, kind),
                },
            )
            .map_err(|_| "cannot read record")?,
    ))
}

// Only v0.8.0 used a one-byte count and a combined payload budget.
mod legacy {
    use super::*;
    pub const MAGIC: &[u8] = b"PCMAC01\0";
    const LIMIT: usize = 128 * M;
    pub fn decode(data: &[u8], key: &Key) -> Result<Vec<(bool, Bytes)>> {
        let (iv, ct) = data
            .strip_prefix(MAGIC)
            .and_then(|s| s.split_at_checked(12))
            .ok_or("legacy header")?;
        let plain = Zeroizing::new(
            Aes256Gcm::new((&**key).into())
                .decrypt(Nonce::from_slice(iv), ct)
                .map_err(|_| "unreadable legacy file")?,
        );
        parse(&plain)
    }
    pub(super) fn parse(raw: &[u8]) -> Result<Vec<(bool, Bytes)>> {
        let (&count, mut bytes) = raw.split_first().ok_or("missing count")?;
        if count > 30 {
            return Err("invalid legacy count".into());
        }
        let mut rows = Vec::new();
        let mut total = 0;
        for _ in 0..count {
            let (head, tail) = bytes.split_at_checked(5).ok_or("short header")?;
            let image = match head[0] {
                0 => false,
                1 => true,
                _ => return Err("invalid kind".into()),
            };
            let size = u32::from_le_bytes(head[1..].try_into()?) as usize;
            total += size;
            let (data, tail) = tail.split_at_checked(size).ok_or("short data")?;
            if total > LIMIT || !valid(image, data) {
                return Err("invalid legacy entry".into());
            }
            rows.push((image, Zeroizing::new(data.to_vec())));
            bytes = tail;
        }
        if !bytes.is_empty() {
            return Err("invalid trailing bytes".into());
        }
        Ok(rows)
    }
    pub fn read(f: File, key: &Key) -> Result<Vec<(bool, Bytes)>> {
        if f.metadata()?.len() > (LIMIT + 1024) as u64 {
            return Err("oversized legacy file".into());
        }
        let mut b = Vec::new();
        f.take((LIMIT + 1025) as u64).read_to_end(&mut b)?;
        decode(&b, key)
    }
}

struct Entry {
    id: i64,
    image: bool,
    // Text is searchable in RAM. For persisted images only the digest stays resident.
    value: Bytes,
    memory_image: Option<Bytes>,
}
struct Vault {
    conn: Connection,
    key: Key,
}
const CHECK: &[u8] = b"Private Clipboard Mac 2";
impl Vault {
    fn connect(path: &Path, key: Key) -> Result<Self> {
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX
                | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        conn.busy_timeout(std::time::Duration::from_millis(250))?;
        conn.execute_batch(
            "PRAGMA trusted_schema=OFF; PRAGMA synchronous=FULL; PRAGMA secure_delete=ON;",
        )?;
        Ok(Self { conn, key })
    }
    fn create(path: &Path, key: Key) -> Result<Self> {
        let v = Self::connect(path, key)?;
        v.conn.execute_batch(
            "PRAGMA auto_vacuum=FULL;
            CREATE TABLE meta(check_value BLOB NOT NULL);
            CREATE TABLE clips(id INTEGER PRIMARY KEY, recent INTEGER UNIQUE NOT NULL,
                value BLOB NOT NULL, png BLOB);",
        )?;
        v.conn.execute(
            "INSERT INTO meta VALUES(?)",
            [seal(&v.key, 0, b'K', CHECK)?],
        )?;
        Ok(v)
    }
    fn read_index(&self) -> Result<(Vec<Entry>, i64)> {
        let check: Vec<u8> = self.conn.query_row(
            "SELECT check_value FROM meta WHERE length(check_value)<128",
            [],
            |r| r.get(0),
        )?;
        if open(&self.key, 0, b'K', &check)?.as_slice() != CHECK {
            return Err("wrong database".into());
        }
        let mut stmt = self.conn.prepare(
            "SELECT id,recent,length(value),value,length(png) FROM clips ORDER BY recent DESC",
        )?;
        let mut rows = stmt.query([])?;
        let mut entries = Vec::new();
        let mut clock = 0;
        while let Some(row) = rows.next()? {
            let id: i64 = row.get(0)?;
            let recent: i64 = row.get(1)?;
            let n: usize = row.get(2)?;
            let png: Option<usize> = row.get(4)?;
            let image = png.is_some();
            if id < 1
                || recent < 1
                || n > 2 * M + 28
                || png.is_some_and(|n| !(36..=48 * M + 28).contains(&n))
            {
                return Err("bad size or order".into());
            }
            let value = open(
                &self.key,
                id,
                if image { b'I' } else { b'T' },
                row.get_ref(3)?.as_blob()?,
            )?;
            let valid_value = if image {
                value.len() == 32
            } else {
                valid(false, &value)
            };
            if !valid_value {
                return Err("bad record".into());
            }
            entries.push(Entry {
                id,
                image,
                value,
                memory_image: None,
            });
            clock = clock.max(recent).max(id);
        }
        Ok((entries, clock))
    }
    fn image(&self, e: &Entry) -> Result<Bytes> {
        let enc: Vec<u8> = self.conn.query_row(
            "SELECT png FROM clips WHERE id=? AND length(png) BETWEEN 36 AND ?",
            params![e.id, 48 * M + 28],
            |r| r.get(0),
        )?;
        let bytes = open(&self.key, e.id, b'P', &enc)?;
        if !valid(true, &bytes) || Sha256::digest(&bytes).as_slice() != e.value.as_slice() {
            return Err("bad image".into());
        }
        Ok(bytes)
    }
    fn insert(&self, id: i64, image: bool, data: &[u8], value: &[u8]) -> Result<()> {
        let v = seal(&self.key, id, if image { b'I' } else { b'T' }, value)?;
        let png = if image {
            Some(seal(&self.key, id, b'P', data)?)
        } else {
            None
        };
        self.conn
            .execute("INSERT INTO clips VALUES(?1,?1,?2,?3)", params![id, v, png])?;
        Ok(())
    }
}
#[derive(Default)]
struct Store {
    entries: Vec<Entry>,
    vault: Option<Vault>,
    clock: i64,
    image_cache: Option<(i64, Bytes)>,
    error: bool,
}
impl Store {
    fn existing(path: &Path, key: Key) -> Result<Self> {
        let v = Vault::connect(path, key)?;
        let (entries, clock) = v.read_index()?;
        Ok(Self {
            entries,
            clock,
            vault: Some(v),
            ..Self::default()
        })
    }
    fn start(path: &Path, key: Key) -> Result<Self> {
        let old = match File::open(path) {
            Ok(mut f) => {
                if !fs::symlink_metadata(path)?.is_file() {
                    return Err("invalid store".into());
                }
                let mut magic = [0; 16];
                f.read_exact(&mut magic)?;
                if magic == *b"SQLite format 3\0" {
                    return Self::existing(path, key);
                }
                if !magic.starts_with(legacy::MAGIC) {
                    return Err("unrecognized file".into());
                }
                use std::io::Seek;
                f.rewind()?;
                legacy::read(f, &key)?
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e.into()),
        };
        // Build next to the original. Never replace it until every item, including each PNG,
        // has been read back from a freshly opened database and compared in original order.
        let mut token = [0; 8];
        getrandom::getrandom(&mut token).map_err(|_| "randomness unavailable")?;
        let tmp = path.with_extension(format!("{:016x}.migrating", u64::from_ne_bytes(token)));
        OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&tmp)?;
        let result = (|| -> Result<()> {
            let v = Vault::create(&tmp, key.clone())?;
            let tx = v.conn.unchecked_transaction()?;
            for (i, (image, b)) in old.iter().rev().enumerate() {
                let digest;
                let value = if *image {
                    digest = Sha256::digest(b);
                    digest.as_slice()
                } else {
                    b.as_slice()
                };
                v.insert(i as i64 + 1, *image, b, value)?;
            }
            tx.commit()?;
            drop(v);
            let mut check = Self::existing(&tmp, key.clone())?;
            if check.entries.len() != old.len() {
                return Err("incomplete migration".into());
            }
            for (i, (image, data)) in old.iter().enumerate() {
                if check.entries[i].image != *image || check.get(i)? != data.as_slice() {
                    return Err("verification failed".into());
                }
            }
            drop(check);
            fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))?;
            File::open(&tmp)?.sync_all()?;
            fs::rename(&tmp, path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result?;
        Self::existing(path, key)
    }
    fn get(&mut self, i: usize) -> Result<&[u8]> {
        let e = self.entries.get(i).ok_or("no entry")?;
        if !e.image {
            return Ok(&e.value);
        }
        if let Some(data) = &e.memory_image {
            return Ok(data);
        }
        if self.image_cache.as_ref().map(|x| x.0) != Some(e.id) {
            self.image_cache = Some((e.id, self.vault.as_ref().ok_or("missing vault")?.image(e)?));
        }
        Ok(&self.image_cache.as_ref().unwrap().1)
    }
    fn put(&mut self, image: bool, b: &[u8]) -> Result<bool> {
        if !valid(image, b) {
            return Ok(false);
        }
        let hash;
        let value = if image {
            hash = Sha256::digest(b);
            hash.as_slice()
        } else {
            b
        };
        let next = self.clock.checked_add(1).ok_or("invalid sequence")?;
        let entry = if let Some(i) = self
            .entries
            .iter()
            .position(|e| e.image == image && e.value.as_slice() == value)
        {
            if i == 0 {
                return Ok(false);
            }
            if let Some(v) = &self.vault {
                if v.conn.execute(
                    "UPDATE clips SET recent=? WHERE id=?",
                    params![next, self.entries[i].id],
                )? != 1
                {
                    return Err("missing item".into());
                }
            }
            self.entries.remove(i)
        } else {
            if let Some(v) = &self.vault {
                v.insert(next, image, b, value)?
            }
            Entry {
                id: next,
                image,
                value: Zeroizing::new(value.to_vec()),
                memory_image: (image && self.vault.is_none()).then(|| Zeroizing::new(b.to_vec())),
            }
        };
        self.clock = next;
        self.entries.insert(0, entry);
        Ok(true)
    }
    fn remove(&mut self, i: usize) -> Result<bool> {
        let Some(e) = self.entries.get(i) else {
            return Ok(false);
        };
        if let Some(v) = &self.vault {
            if v.conn.execute("DELETE FROM clips WHERE id=?", [e.id])? != 1 {
                return Err("missing item".into());
            }
        }
        self.entries.remove(i);
        self.image_cache = None;
        Ok(true)
    }
    fn clear(&mut self) -> Result<bool> {
        if let Some(v) = &self.vault {
            v.conn.execute("DELETE FROM clips", [])?;
        }
        self.entries.clear();
        self.image_cache = None;
        Ok(true)
    }
    fn report(&mut self, r: Result<bool>) -> bool {
        self.error = r.is_err();
        r.unwrap_or(false)
    }
}
mod bridge {
    use super::*;
    // The caller supplies valid pointers and lengths. Borrowed bytes expire on the next
    // mutable store call. Text-only access avoids reading image payloads during search.
    #[no_mangle]
    unsafe extern "C" fn pc_open(path: *const c_char, key: *const [u8; 32]) -> *mut Store {
        let result = if path.is_null() || key.is_null() {
            None
        } else {
            let file = std::ffi::OsStr::from_bytes(CStr::from_ptr(path).to_bytes());
            Store::start(Path::new(file), Zeroizing::new(*key)).ok()
        };
        Box::into_raw(Box::new(result.unwrap_or_default()))
    }
    #[no_mangle]
    unsafe extern "C" fn pc_close(s: *mut Store) {
        drop(Box::from_raw(s))
    }
    #[no_mangle]
    extern "C" fn pc_status(s: &Store) -> i32 {
        if s.vault.is_none() {
            1
        } else if s.error {
            2
        } else {
            0
        }
    }
    #[no_mangle]
    extern "C" fn pc_count(s: &Store) -> usize {
        s.entries.len()
    }
    #[no_mangle]
    extern "C" fn pc_text(s: &Store, i: usize, size: &mut usize) -> *const u8 {
        *size = 0;
        let Some(e) = s.entries.get(i).filter(|e| !e.image) else {
            return std::ptr::null();
        };
        *size = e.value.len();
        e.value.as_ptr()
    }
    #[no_mangle]
    extern "C" fn pc_get(s: &mut Store, i: usize, size: &mut usize, image: &mut bool) -> *const u8 {
        *size = 0;
        *image = false;
        let Some(e) = s.entries.get(i) else {
            return std::ptr::null();
        };
        *image = e.image;
        match s.get(i) {
            Ok(bytes) => {
                *size = bytes.len();
                bytes.as_ptr()
            }
            Err(_) => {
                s.error = true;
                std::ptr::null()
            }
        }
    }
    #[no_mangle]
    unsafe extern "C" fn pc_put(s: &mut Store, image: bool, p: *const u8, len: usize) -> bool {
        if p.is_null() || len > 48 * M {
            return false;
        }
        let r = s.put(image, std::slice::from_raw_parts(p, len));
        s.report(r)
    }
    #[no_mangle]
    extern "C" fn pc_clear(s: &mut Store) -> bool {
        let r = s.clear();
        s.report(r)
    }
    #[no_mangle]
    extern "C" fn pc_delete(s: &mut Store, i: usize) -> bool {
        let r = s.remove(i);
        s.report(r)
    }
}
#[cfg(test)]
mod tests;
