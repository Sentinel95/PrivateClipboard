use super::*;
use serde_json::{Value, json};
use vault::Vault;
const BAD: &str = "Could not read old history. Original left intact.";

pub(super) fn legacy_dimensions(value: &Value) -> ClipResult<(u64, u32, u32)> {
    let key = value["image"].as_u64().ok_or(BAD)?;
    let dim = |name: &str| {
        value[name]
            .as_u64()
            .and_then(|v| u32::try_from(v).ok())
            .ok_or(BAD)
    };
    let (w, h) = (dim("width")?, dim("height")?);
    dimensions(w, h, MAX_PIXELS)?;
    Ok((key, w, h))
}
pub(super) fn legacy(path: &Path) -> ClipResult<Vec<Value>> {
    if !path.try_exists().map_err(|_| BAD)? {
        return Ok(vec![]);
    }
    let mut data = Sensitive(read_limited(path, MAX_INDEX + INDEX_HEADER.len())?);
    if let Some(payload) = data.0.strip_prefix(INDEX_HEADER) {
        data = open_index(&mut payload.to_vec())?;
    } else if path.extension().is_some_and(|s| s == "dpapi") {
        return Err(BAD);
    }
    serde_json::from_slice(data.0.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data.0)).map_err(|_| BAD)
}
pub(super) fn as_value(entry: &Entry) -> Value {
    match entry {
        Entry::Text(t) => Value::String(t.to_string()),
        Entry::Image(p) => json!({"image":p.key,"width":p.w,"height":p.h}),
    }
}
fn migrate(path: &Path, rows: &[Value]) -> ClipResult<()> {
    // Stage a complete database in the same directory. Never put cleartext
    // clipboard bytes into SQLite, its rollback journal, or a temporary file.
    let tmp = path.with_extension("tray.tmp");
    let result = (|| {
        if tmp.try_exists().map_err(|_| IO_ERROR)? {
            fs::remove_file(&tmp).map_err(|_| IO_ERROR)?;
        }
        fs::File::create_new(&tmp).map_err(|_| IO_ERROR)?;
        let mut vault = Vault::create(&tmp)?;
        for value in rows.iter().rev() {
            if let Some(s) = value.as_str() {
                if s.len() > MAX_BYTES {
                    return Err(BAD);
                }
                vault.insert(value.clone(), None)?;
            } else {
                let (key, w, h) = legacy_dimensions(value)?;
                let png = read_limited(&img_path(path, key, false), MAX_PNG)?;
                let img = decode_blob(&png, MAX_PIXELS)?;
                if img.dimensions() != (w, h) {
                    return Err(BAD);
                }
                let thumb = encode_png(&make_thumb(&img))?;
                vault.insert(value.clone(), Some((&png, &thumb)))?;
            }
        }
        drop(vault);
        let (verified, items) = Vault::load(&tmp)?;
        if !items.iter().map(as_value).eq(rows.iter().cloned()) {
            return Err(BAD);
        }
        for entry in &items {
            if let Entry::Image(p) = entry {
                if p.bytes(&tmp, false)? != read_limited(&img_path(path, p.key, false), MAX_PNG)? {
                    return Err(BAD);
                }
                p.bytes(&tmp, true)?;
            }
        }
        drop(verified);
        fs::rename(&tmp, path).map_err(|_| IO_ERROR)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
impl Archive {
    #[cfg(test)]
    pub(super) fn open(path: PathBuf) -> Result<Self, String> {
        Self::upgrade(path, open_index).map(|v| v.0)
    }
    pub(super) fn upgrade(
        path: PathBuf,
        open_old: OpenOldFile,
    ) -> Result<(Self, &'static str), String> {
        let mut warning = "";
        let from_json = if path.file_name().is_some_and(|v| v == "history.dpapi") {
            path.with_file_name("history.json")
        } else {
            path.clone()
        };
        if !vault::encrypted(&path).map_err(|e| e.to_string())? {
            let existing = path.try_exists().map_err(|e| e.to_string())?;
            let mut rows = legacy(if existing { &path } else { &from_json })?;
            let old = path.with_file_name("passwords.dpapi");
            if !existing && old.try_exists().unwrap_or(true) {
                match read_limited(&old, 16 * 1024 * 1024)
                    .and_then(|mut data| open_old(&mut data))
                    .and_then(|v| legacy_texts(&v.0))
                {
                    Ok(entries) => {
                        for entry in &entries {
                            let row = as_value(entry);
                            if !rows.contains(&row) {
                                rows.push(row)
                            }
                        }
                    }
                    Err(_) => warning = "Old history unavailable. It was left intact.",
                }
            }
            migrate(&path, &rows)?;
        }
        let (vault, items) = Vault::load(&path)?;
        // Only remove prior app-owned PNGs after verification. Leave any
        // unrelated files alone, even if they are in the app's Images folder.
        if img_dir(&path).is_dir() {
            for entry in &items {
                let Entry::Image(p) = entry else { continue };
                let original = img_path(&path, p.key, false);
                let small = img_path(&path, p.key, true);
                if !original.try_exists().unwrap_or(true) && !small.try_exists().unwrap_or(true) {
                    continue;
                }
                if original.try_exists().unwrap_or(true)
                    && !matches!((p.bytes(&path,false),read_limited(&original,MAX_PNG)),(Ok(saved),Ok(old)) if saved==old)
                {
                    warning = "Old PNG differs. Check Images.";
                    continue;
                }
                for f in [small, original] {
                    if let Err(e) = fs::remove_file(f)
                        && e.kind() != io::ErrorKind::NotFound
                    {
                        warning = "Old PNG still on disk. Check Images.";
                    }
                }
            }
        }
        if path != from_json
            && from_json.try_exists().unwrap_or(true)
            && vault::protect_backup(&from_json).is_err()
        {
            warning = "Old JSON could not be encrypted. Check files.";
        }
        Ok((
            Self {
                path,
                items,
                vault: Some(vault),
                storage: Storage::Primary,
                revision: 0,
            },
            warning,
        ))
    }
    pub(super) fn capture(&mut self, source: Snapshot) -> ClipResult<()> {
        if self.storage == Storage::Memory && !matches!(source, Snapshot::Text(_)) {
            return Err("Storage unavailable. Text only this session.");
        }
        let item = match source {
            Snapshot::Text(text) => {
                if text.is_empty() {
                    return Ok(());
                }
                if text.len() > MAX_BYTES {
                    return Err("Skipped text larger than 2 MB.");
                }
                Entry::from(text)
            }
            source => {
                let img = match source {
                    Snapshot::Encoded(data) => decode_blob(&data, MAX_PIXELS)?,
                    Snapshot::Dib(data) => decode_dib(&data)?,
                    Snapshot::LocalFile(path) => {
                        if image_format(&path).is_none() {
                            return Ok(());
                        }
                        #[cfg(windows)]
                        if !win::local_image(&path) {
                            return Ok(());
                        }
                        decode_blob(&read_limited(&path, MAX_PNG)?, MAX_PIXELS)?
                    }
                    Snapshot::Text(_) => unreachable!(),
                };
                self.vault
                    .as_mut()
                    .ok_or(IO_ERROR)?
                    .picture(&self.path, &self.items, img)?
            }
        };
        let index = self.items.iter().position(|e| e == &item);
        if index == Some(0) {
            return Ok(());
        }
        if let Some(db) = &mut self.vault {
            if let Some(i) = index {
                db.promote(i)?;
            } else if matches!(&item, Entry::Text(_)) {
                db.insert(as_value(&item), None)?;
            }
        }
        if let Some(i) = index {
            self.items.remove(i);
        }
        self.items.insert(0, item);
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }
    pub(super) fn clear(&mut self, revision: u64) -> ClipResult<()> {
        if revision != self.revision {
            return Err("New item arrived. Confirm again to clear.");
        }
        if let Some(db) = &mut self.vault {
            db.clear()?;
        }
        self.items.clear();
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }
}

#[cfg(test)]
pub(super) fn store(path: &Path, items: &[Entry]) -> io::Result<()> {
    migrate(path, &items.iter().map(as_value).collect::<Vec<_>>()).map_err(io::Error::other)
}
#[cfg(test)]
pub(super) fn load_history(path: &Path) -> Result<Vec<Entry>, String> {
    if !path.exists() {
        return Ok(vec![]);
    }
    Archive::open(path.to_owned()).map(|a| a.items)
}
