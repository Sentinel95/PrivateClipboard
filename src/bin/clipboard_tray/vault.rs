// SQLite only receives ciphertext and bookkeeping fields. The OS protects
// one random key per history. Every value has an independent random nonce.
use super::*;
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305 as Cipher, XNonce,
    aead::{Aead, OsRng, Payload, rand_core::RngCore},
};
use rusqlite::{Connection, OpenFlags, params};

const BAD: &str = "Could not open encrypted history.";
const MAGIC: &[u8; 16] = b"SQLite format 3\0";
type Result<T> = ClipResult<T>;

#[derive(Clone)]
pub(super) struct Key(Arc<Cipher>);
impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Key(redacted)")
    }
}
impl Key {
    fn random() -> Result<Sensitive> {
        let mut bytes = Sensitive(vec![0; 32]);
        OsRng.try_fill_bytes(&mut bytes.0).map_err(|_| IO_ERROR)?;
        Ok(bytes)
    }
    fn from_key(bytes: &[u8]) -> Result<Self> {
        Ok(Self(Arc::new(
            Cipher::new_from_slice(bytes).map_err(|_| BAD)?,
        )))
    }
    fn seal(&self, kind: &str, id: i64, bytes: &[u8]) -> Result<Vec<u8>> {
        let mut nonce = [0u8; 24];
        OsRng.try_fill_bytes(&mut nonce).map_err(|_| IO_ERROR)?;
        let aad = format!("PrivateClipboard/7/{kind}/{id}");
        let payload = self
            .0
            .encrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: bytes,
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| IO_ERROR)?;
        let mut out = Vec::with_capacity(24 + payload.len());
        out.extend(nonce);
        out.extend(payload);
        Ok(out)
    }
    fn open(&self, kind: &str, id: i64, bytes: &[u8]) -> Result<Vec<u8>> {
        let (nonce, data) = bytes.split_first_chunk::<24>().ok_or(BAD)?;
        let aad = format!("PrivateClipboard/7/{kind}/{id}");
        self.0
            .decrypt(
                XNonce::from_slice(nonce),
                Payload {
                    msg: data,
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| BAD)
    }
}
// Only unit tests on non-Windows use an ephemeral wrapping key. A production
// binary cannot create a store without Windows account protection.
#[cfg(all(test, not(windows)))]
fn test_user() -> &'static Key {
    static USER: std::sync::OnceLock<Key> = std::sync::OnceLock::new();
    USER.get_or_init(|| Key::from_key(&Key::random().unwrap().0).unwrap())
}
fn wrap(bytes: &mut [u8]) -> Result<Sensitive> {
    #[cfg(windows)]
    {
        win::seal_data(bytes)
    }
    #[cfg(all(test, not(windows)))]
    {
        test_user().seal("test", 0, bytes).map(Sensitive)
    }
    #[cfg(all(not(test), not(windows)))]
    {
        let _ = bytes;
        Err(BAD)
    }
}
fn unwrap_key(bytes: &mut [u8]) -> Result<Sensitive> {
    #[cfg(windows)]
    {
        win::open_data(bytes)
    }
    #[cfg(all(test, not(windows)))]
    {
        test_user().open("test", 0, bytes).map(Sensitive)
    }
    #[cfg(all(not(test), not(windows)))]
    {
        let _ = bytes;
        Err(BAD)
    }
}

pub(super) struct Vault {
    db: Connection,
    secret: Key,
    ids: Vec<i64>,
    latest: i64,
}
fn connect(path: &Path, flags: OpenFlags) -> Result<Connection> {
    let db = Connection::open_with_flags(path, flags).map_err(|_| IO_ERROR)?;
    db.execute_batch(
        "PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY; PRAGMA secure_delete=ON;",
    )
    .map_err(|_| IO_ERROR)?;
    Ok(db)
}

pub(super) fn encrypted(path: &Path) -> io::Result<bool> {
    match fs::File::open(path) {
        Ok(mut f) => {
            let mut head = [0; 16];
            Ok(f.read(&mut head)? == head.len() && &head == MAGIC)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

impl Vault {
    pub(super) fn create(path: &Path) -> Result<Self> {
        let db = connect(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
        )?;
        let mut raw = Key::random()?;
        let secret = Key::from_key(&raw.0)?;
        let key = wrap(&mut raw.0)?;
        db.execute_batch("PRAGMA auto_vacuum=FULL;
            CREATE TABLE meta(key BLOB NOT NULL);
            CREATE TABLE clips(id INTEGER PRIMARY KEY, recent INTEGER UNIQUE NOT NULL, data BLOB NOT NULL);
            CREATE TABLE images(id INTEGER PRIMARY KEY, png BLOB NOT NULL, thumb BLOB NOT NULL);
            PRAGMA user_version=7;").map_err(|_|IO_ERROR)?;
        db.execute("INSERT INTO meta VALUES (?)", [&key.0])
            .map_err(|_| IO_ERROR)?;
        Ok(Self {
            db,
            secret,
            ids: vec![],
            latest: 0,
        })
    }
    pub(super) fn load(path: &Path) -> Result<(Self, Vec<Entry>)> {
        let db = connect(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        let version: i64 = db
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(|_| BAD)?;
        if version != 7 {
            return Err(BAD);
        }
        let mut wrapped: Vec<u8> = db
            .query_row("SELECT key FROM meta WHERE length(key)<65536", [], |r| {
                r.get(0)
            })
            .map_err(|_| BAD)?;
        let secret = Key::from_key(&unwrap_key(&mut wrapped)?.0)?;
        let mut ids = Vec::new();
        let mut items = Vec::new();
        let mut latest = 0;
        {
            let mut stmt = db
                .prepare("SELECT id,recent,data FROM clips ORDER BY recent DESC")
                .map_err(|_| BAD)?;
            let mut rows = stmt.query([]).map_err(|_| BAD)?;
            while let Some(row) = rows.next().map_err(|_| BAD)? {
                let id: i64 = row.get(0).map_err(|_| BAD)?;
                let recent: i64 = row.get(1).map_err(|_| BAD)?;
                latest = latest.max(recent).max(id);
                let raw: Vec<u8> = row.get(2).map_err(|_| BAD)?;
                let clear = Sensitive(secret.open("record", id, &raw)?);
                let value: serde_json::Value = serde_json::from_slice(&clear.0).map_err(|_| BAD)?;
                let item = match value {
                    serde_json::Value::String(s) if s.len() <= MAX_BYTES => Entry::from(s),
                    v => {
                        let (key, w, h) = legacy_dimensions(&v)?;
                        Entry::Image(Arc::new(Picture {
                            key,
                            w,
                            h,
                            id,
                            secret: secret.clone(),
                        }))
                    }
                };
                ids.push(id);
                items.push(item);
            }
        }
        Ok((
            Self {
                db,
                secret,
                ids,
                latest,
            },
            items,
        ))
    }
    pub(super) fn insert(
        &mut self,
        value: serde_json::Value,
        pixels: Option<(&[u8], &[u8])>,
    ) -> Result<i64> {
        let id = self.latest.checked_add(1).ok_or(IO_ERROR)?;
        let clear = Sensitive(serde_json::to_vec(&value).map_err(|_| IO_ERROR)?);
        let data = self.secret.seal("record", id, &clear.0)?;
        let tx = self.db.transaction().map_err(|_| IO_ERROR)?;
        tx.execute("INSERT INTO clips VALUES (?1,?1,?2)", params![id, data])
            .map_err(|_| IO_ERROR)?;
        if let Some((png, thumb)) = pixels {
            let png = self.secret.seal("png", id, png)?;
            let thumb = self.secret.seal("thumb", id, thumb)?;
            tx.execute("INSERT INTO images VALUES (?,?,?)", params![id, png, thumb])
                .map_err(|_| IO_ERROR)?;
        }
        tx.commit().map_err(|_| IO_ERROR)?;
        self.latest = id;
        self.ids.insert(0, id);
        Ok(id)
    }
    pub(super) fn promote(&mut self, index: usize) -> Result<()> {
        let id = *self.ids.get(index).ok_or(BAD)?;
        let seq = self.latest.checked_add(1).ok_or(IO_ERROR)?;
        if self
            .db
            .execute("UPDATE clips SET recent=? WHERE id=?", params![seq, id])
            .map_err(|_| IO_ERROR)?
            != 1
        {
            return Err(IO_ERROR);
        }
        self.latest = seq;
        self.ids.remove(index);
        self.ids.insert(0, id);
        Ok(())
    }
    pub(super) fn clear(&mut self) -> Result<()> {
        let tx = self.db.transaction().map_err(|_| IO_ERROR)?;
        tx.execute_batch("DELETE FROM images; DELETE FROM clips;")
            .map_err(|_| IO_ERROR)?;
        tx.commit().map_err(|_| IO_ERROR)?;
        self.ids.clear();
        Ok(())
    }
    pub(super) fn picture(
        &mut self,
        path: &Path,
        items: &[Entry],
        img: RgbaImage,
    ) -> Result<Entry> {
        let (w, h) = img.dimensions();
        dimensions(w, h, MAX_PIXELS)?;
        let png = encode_png(&img)?;
        let mut key = fingerprint(&png);
        loop {
            let Some(Entry::Image(pic)) = items.iter().find(|e| e.key() == Some(key)) else {
                break;
            };
            if pic.bytes(path, false)? == png {
                return Ok(Entry::Image(pic.clone()));
            }
            key = key.wrapping_add(1);
        }
        let small = encode_png(&make_thumb(&img))?;
        let id = self.insert(
            serde_json::json!({"image":key,"width":w,"height":h}),
            Some((&png, &small)),
        )?;
        Ok(Entry::Image(Arc::new(Picture {
            key,
            w,
            h,
            id,
            secret: self.secret.clone(),
        })))
    }
}

impl Picture {
    pub(super) fn bytes(&self, path: &Path, thumb: bool) -> Result<Vec<u8>> {
        let db = connect(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let (kind, query) = if thumb {
            (
                "thumb",
                "SELECT thumb FROM images WHERE id=? AND length(thumb)<=524328",
            )
        } else {
            (
                "png",
                "SELECT png FROM images WHERE id=? AND length(png)<=50331688",
            )
        };
        let blob: Vec<u8> = db
            .query_row(query, [self.id], |r| r.get(0))
            .map_err(|_| MISSING)?;
        self.secret.open(kind, self.id, &blob).map_err(|_| MISSING)
    }
    pub(super) fn thumbnail(&self, path: &Path) -> Result<RgbaImage> {
        if let Ok(img) = self
            .bytes(path, true)
            .and_then(|bytes| decode_blob(&bytes, (THUMB_W * THUMB_H) as u64))
            && img.width() <= THUMB_W
            && img.height() <= THUMB_H
        {
            return Ok(img);
        }
        let full = decode_blob(&self.bytes(path, false)?, MAX_PIXELS)?;
        Ok(make_thumb(&full))
    }
}

// Older builds intentionally kept this file for recovery. Preserve its bytes
// separately under account protection, without re-importing stale entries.
pub(super) fn protect_backup(path: &Path) -> Result<()> {
    use std::io::Write;
    let mut bytes = Sensitive(read_limited(path, MAX_INDEX)?);
    let backup = path.with_file_name("history.legacy.dpapi");
    if !backup.try_exists().map_err(|_| IO_ERROR)? {
        let wrapped = wrap(&mut bytes.0)?;
        let mut out = fs::File::create_new(&backup).map_err(|_| IO_ERROR)?;
        out.write_all(&wrapped.0)
            .and_then(|_| out.sync_all())
            .map_err(|_| IO_ERROR)?;
    }
    let mut saved = read_limited(&backup, MAX_INDEX)?;
    if unwrap_key(&mut saved)?.0 != bytes.0 {
        return Err(BAD);
    }
    if read_limited(path, MAX_INDEX)? != bytes.0 {
        return Err(BAD);
    }
    fs::remove_file(path).map_err(|_| IO_ERROR)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn authenticated_values_require_the_right_key_row_and_field() {
        let key = Key::from_key(&Key::random().unwrap().0).unwrap();
        let other = Key::from_key(&Key::random().unwrap().0).unwrap();
        let mut blob = key.seal("png", 3, b"example").unwrap();
        assert_eq!(key.open("png", 3, &blob).unwrap(), b"example");
        assert_ne!(blob, key.seal("png", 3, b"example").unwrap());
        assert!(other.open("png", 3, &blob).is_err());
        assert!(key.open("thumb", 3, &blob).is_err());
        assert!(key.open("png", 2, &blob).is_err());
        *blob.last_mut().unwrap() ^= 1;
        assert!(key.open("png", 3, &blob).is_err());
    }
}
