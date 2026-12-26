//! The `.limedb` package: a ZIP file with a manifest. This module reads a package strictly.
//!
//! The reader refuses each feature that this module does not write or that hides data: ZIP64,
//! encryption, links, repeated names, overlapping data, and data after the directory. It ignores
//! bytes between two entries, because other ZIP programs write a data descriptor there.
use crate::common::KEPT;
use crate::failure::{Code, Failure, Result, fail};
use flate2::{Compression, Crc, read::DeflateDecoder, write::DeflateEncoder};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};

/// Format 1 has no tables and no model version. This module reads both formats.
pub const FORMAT: u64 = 2;
pub const KIND: &str = "full-backup";
pub const MANIFEST: &str = "manifest.json";
/// The product name in a package of LIME.
pub const LIME: &str = "LIME";
/// The schema name for a database of released LIME. The version in the database is the only one.
pub const LIME_SCHEMA: &str = "lime";
/// Stay below 2^32, because the package has no ZIP64 data.
pub const MAX_TOTAL: u64 = 2 << 30;
pub const MAX_FILES: usize = 256;
const MAX_MANIFEST: u64 = 1 << 20;

const LOCAL: u32 = 0x0403_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const END: u32 = 0x0605_4b50;
const UTF8: u16 = 0x0800;
const ENCRYPTED: u16 = 0x2041;
const STORED: u16 = 0;
const DEFLATE: u16 = 8;
const DATE: u16 = 0x21; // 1980-01-01. The manifest has the time of the backup.

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Copy at most `limit` bytes. Return the size and the SHA-256 value.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn copy(input: &mut dyn Read, output: &mut dyn Write, limit: u64) -> Result<(u64, String)> {
    let (size, _, sha) = transfer(input, output, limit, false)?;
    Ok((size, sha))
}

// A read error in a package means damage. Other errors come from the system.
fn transfer(
    input: &mut dyn Read,
    output: &mut dyn Write,
    limit: u64,
    package: bool,
) -> Result<(u64, u32, String)> {
    let mut buffer = vec![0; 1 << 16];
    let (mut size, mut crc, mut sha) = (0, Crc::new(), Sha256::new());
    loop {
        let count = match input.read(&mut buffer) {
            Ok(count) => count,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) if package => return fail(Code::Damaged, "data"),
            Err(e) => return Err(e.into()),
        };
        if count == 0 {
            return Ok((size, crc.sum(), hex(&sha.finalize())));
        }
        size += count as u64;
        crate::progress::bytes(count as u64)?;
        if size > limit {
            return fail(Code::TooLarge, "file");
        }
        crc.update(&buffer[..count]);
        sha.update(&buffer[..count]);
        output.write_all(&buffer[..count])?;
    }
}

struct Written {
    name: String,
    method: u16,
    offset: u32,
    fields: [u8; 12], // CRC, compressed size, size
}

pub struct Writer {
    out: File,
    entries: Vec<Written>,
    total: u64,
}

fn put(out: &mut Vec<u8>, words: &[u16]) {
    words.iter().for_each(|w| out.extend(w.to_le_bytes()));
}

impl Writer {
    pub fn new(out: File) -> Self {
        Self {
            out,
            entries: Vec::new(),
            total: 0,
        }
    }

    /// `pack` is false for the learning file of LIME. Released LIME for iOS refuses a package with an
    /// entry that becomes more than 100 times larger, and an almost empty database is close to this.
    pub fn add(&mut self, name: &str, input: &mut dyn Read, pack: bool) -> Result<(u64, String)> {
        let method = if pack { DEFLATE } else { STORED };
        let offset = self.out.stream_position()?;
        let mut head = LOCAL.to_le_bytes().to_vec();
        put(&mut head, &[20, UTF8, method, 0, DATE]);
        head.extend([0; 12]);
        put(&mut head, &[name.len() as u16, 0]);
        head.extend(name.as_bytes());
        self.out.write_all(&head)?;
        let start = offset + head.len() as u64;
        let limit = MAX_TOTAL - self.total;
        let mut out = io::BufWriter::new(&self.out);
        let (size, crc, sha) = if pack {
            let mut encoder = DeflateEncoder::new(&mut out, Compression::default());
            let result = transfer(input, &mut encoder, limit, false)?;
            encoder.finish()?;
            result
        } else {
            transfer(input, &mut out, limit, false)?
        };
        out.flush()?;
        drop(out);
        self.total += size;
        let end = self.out.stream_position()?;
        if end > MAX_TOTAL {
            return fail(Code::TooLarge, "package");
        }
        let mut fields = [0; 12];
        for (part, value) in fields.chunks_mut(4).zip([crc, (end - start) as u32, size as u32]) {
            part.copy_from_slice(&value.to_le_bytes());
        }
        self.out.seek(SeekFrom::Start(offset + 14))?;
        self.out.write_all(&fields)?;
        self.out.seek(SeekFrom::Start(end))?;
        self.entries.push(Written {
            name: name.to_string(),
            method,
            offset: offset as u32,
            fields,
        });
        Ok((size, sha))
    }

    pub fn finish(mut self) -> Result<()> {
        let start = self.out.stream_position()?;
        let mut data = Vec::new();
        for entry in &self.entries {
            data.extend(CENTRAL.to_le_bytes());
            put(&mut data, &[20, 20, UTF8, entry.method, 0, DATE]);
            data.extend(entry.fields);
            put(&mut data, &[entry.name.len() as u16, 0, 0, 0, 0, 0, 0]);
            data.extend(entry.offset.to_le_bytes());
            data.extend(entry.name.as_bytes());
        }
        let size = data.len() as u32;
        let count = self.entries.len() as u16;
        data.extend(END.to_le_bytes());
        put(&mut data, &[0, 0, count, count]);
        data.extend(size.to_le_bytes());
        data.extend((start as u32).to_le_bytes());
        put(&mut data, &[0]);
        self.out.write_all(&data)?;
        self.out.sync_all()?;
        Ok(())
    }
}

/// A relative path with `/`, which has the same meaning on each platform.
fn safe(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && !name.chars().any(|c| c.is_control() || "\\:*?\"<>|".contains(c))
        && name
            .split('/')
            .all(|part| !part.is_empty() && !part.ends_with(['.', ' ']) && !part.starts_with(' '))
}

/// Old LIME versions wrote these names with a slash in front. Each other name of this form is unsafe.
fn plain(name: &str) -> &str {
    match name.strip_prefix('/') {
        Some(rest) if matches!(rest, "databases/lime.db" | "databases/lime.db-journal" | "shared_prefs.bak") => rest,
        _ => name,
    }
}

pub struct Entry {
    pub name: String,
    pub size: u64,
    deflate: bool,
    crc: u32,
    start: u64,
    pub packed: u64,
}

pub struct Reader {
    file: File,
    pub entries: Vec<Entry>,
}

struct Fields<'a>(&'a [u8]);

impl<'a> Fields<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let Some((head, rest)) = self.0.split_at_checked(count) else {
            return fail(Code::Damaged, "ZIP directory");
        };
        self.0 = rest;
        Ok(head)
    }
    fn short(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn long(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
}

impl Reader {
    pub fn open(mut file: File) -> Result<Self> {
        let length = file.metadata()?.len();
        let mut end = [0; 22];
        if length < 22 {
            return fail(Code::NotBackup, "ZIP");
        }
        file.seek(SeekFrom::Start(length - 22))?;
        file.read_exact(&mut end)?;
        let mut end = Fields(&end);
        if end.long()? != END {
            // A cut package still starts with an entry.
            let mut first = [0; 4];
            file.seek(SeekFrom::Start(0))?;
            file.read_exact(&mut first)?;
            let zip = u32::from_le_bytes(first) == LOCAL;
            return fail(if zip { Code::Damaged } else { Code::NotBackup }, "ZIP");
        }
        let disks = end.long()?;
        let (here, count) = (end.short()?, end.short()?);
        let (size, offset) = (u64::from(end.long()?), u64::from(end.long()?));
        if usize::from(count) > MAX_FILES {
            return fail(Code::TooLarge, "number of files");
        }
        if disks != 0 || here != count || offset + size != length - 22 || size > 1 << 20 {
            return fail(Code::Damaged, "ZIP directory");
        }
        let mut data = vec![0; size as usize];
        file.seek(SeekFrom::Start(offset))?;
        file.read_exact(&mut data)?;
        let mut data = Fields(&data);
        let (mut entries, mut names, mut total) = (Vec::new(), HashSet::new(), 0);
        for _ in 0..count {
            if data.long()? != CENTRAL {
                return fail(Code::Damaged, "ZIP directory");
            }
            let system = data.short()? >> 8;
            data.short()?;
            let (flags, method) = (data.short()?, data.short()?);
            data.long()?;
            let crc = data.long()?;
            let (packed, size) = (u64::from(data.long()?), u64::from(data.long()?));
            let (name, extra, comment) = (data.short()?, data.short()?, data.short()?);
            data.long()?;
            let mode = data.long()? >> 16;
            let local = u64::from(data.long()?);
            let Ok(stored) = std::str::from_utf8(data.take(name.into())?) else {
                return fail(Code::Unsafe, "name");
            };
            let name = plain(stored);
            data.take(usize::from(extra) + usize::from(comment))?;
            // Unix systems store the type of the file. Permit a normal file only.
            let link = system == 3 && !matches!(mode & 0xf000, 0 | 0x8000);
            if !safe(name) || link || !names.insert(name.to_lowercase()) {
                return fail(Code::Unsafe, name);
            }
            if flags & ENCRYPTED != 0 || !matches!(method, STORED | DEFLATE) {
                return fail(Code::Damaged, name);
            }
            total += size;
            if total > MAX_TOTAL {
                return fail(Code::TooLarge, name);
            }
            entries.push((local, name.to_string(), stored.to_string(), method, crc, packed, size));
        }
        if !data.0.is_empty() {
            return fail(Code::Damaged, "ZIP directory");
        }
        // Two entries must not share data. A small file could otherwise expand many times.
        entries.sort();
        let mut free = 0;
        let mut result = Vec::new();
        for (local, name, stored, method, crc, packed, size) in entries {
            let mut head = [0; 30];
            file.seek(SeekFrom::Start(local))?;
            if local < free || local + 30 > offset {
                return fail(Code::Damaged, &name);
            }
            file.read_exact(&mut head)?;
            let mut head = Fields(&head);
            let signature = head.long()?;
            head.take(4)?;
            let same = head.short()? == method;
            head.take(16)?;
            let (length, extra) = (head.short()?, head.short()?);
            let mut found = vec![0; length.into()];
            file.read_exact(&mut found)?;
            let start = local + 30 + u64::from(length) + u64::from(extra);
            free = start + packed;
            if signature != LOCAL || !same || found != stored.as_bytes() || free > offset {
                return fail(Code::Damaged, &name);
            }
            result.push(Entry {
                name,
                size,
                deflate: method == DEFLATE,
                crc,
                start,
                packed,
            });
        }
        Ok(Self {
            file,
            entries: result,
        })
    }

    /// Unpack one entry and check its size and CRC. Return the SHA-256 value.
    pub fn extract(&self, entry: &Entry, output: &mut dyn Write) -> Result<String> {
        let mut file = &self.file;
        file.seek(SeekFrom::Start(entry.start))?;
        let data = file.take(entry.packed);
        let result = if entry.deflate {
            transfer(&mut DeflateDecoder::new(data), output, entry.size, true)
        } else {
            transfer(&mut { data }, output, entry.size, true)
        };
        match result {
            Ok((size, crc, sha)) if size == entry.size && crc == entry.crc => Ok(sha),
            // More data than the directory permits is damage. The total has its own limit.
            Err(Failure { code: Code::Damaged | Code::TooLarge, .. }) | Ok(_) => {
                fail(Code::Damaged, &entry.name)
            }
            Err(e) => Err(e),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub path: String,
    pub role: String,
    pub size: u64,
    pub sha256: String,
}

/// A filled LIME table in the database of the package.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub name: String,
    pub rows: i32,
    /// The `im` rows of the table. For `scj`, the version identifies the supplied file.
    pub version: String,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Manifest {
    pub product: String,
    pub platform: String,
    pub version: String,
    pub created: String,
    pub database: String,
    pub schema: String,
    pub schema_version: i32,
    /// The version of `ngram`, or 0 for format 1.
    pub ngram_schema: i32,
    /// The version of the supplied model rows, or 0 if the package does not have it.
    pub ngram_data: i32,
    /// The database contains the supplied rows of the model.
    pub model: bool,
    /// The identity of the converter, or an empty text.
    pub converter: String,
    pub tables: Vec<Table>,
    pub files: Vec<Item>,
}

/// The role of the learning file in a package of a test version of LIME 7.
#[cfg_attr(not(windows), allow(dead_code))]
pub const LEARNING: &str = "learning";
/// The role of the rollback journal in a package of released LIME.
pub const JOURNAL: &str = "database-journal";

impl Manifest {
    /// Describe a package of released LIME, which has no manifest. Return None for another file.
    pub fn of_released_lime(package: &Reader) -> Result<Option<Self>> {
        let find = |name: &str| package.entries.iter().find(|e| e.name.rsplit('/').next() == Some(name));
        if package.entries.iter().any(|e| e.name == MANIFEST) {
            return Ok(None);
        }
        let (Some(database), journal) = (find("lime.db"), find("lime.db-journal")) else {
            return Ok(None);
        };
        let mut files = Vec::new();
        for entry in &package.entries {
            let role = if std::ptr::eq(entry, database) {
                "database"
            } else if journal.is_some_and(|j| std::ptr::eq(entry, j)) {
                JOURNAL
            } else {
                &entry.name
            };
            files.push(Item {
                path: entry.name.clone(),
                role: role.to_string(),
                size: entry.size,
                sha256: package.extract(entry, &mut io::sink())?,
            });
        }
        Ok(Some(Self {
            product: LIME.to_string(),
            platform: String::new(),
            version: String::new(),
            created: String::new(),
            database: database.name.clone(),
            schema: LIME_SCHEMA.to_string(),
            schema_version: 0,
            ngram_schema: 0,
            ngram_data: 0,
            model: false,
            converter: String::new(),
            tables: Vec::new(),
            files,
        }))
    }

    pub fn write(&self) -> Vec<u8> {
        let files: Vec<_> = self
            .files
            .iter()
            .map(|f| json!({"path": f.path, "role": f.role, "size": f.size, "sha256": f.sha256}))
            .collect();
        let tables: serde_json::Map<_, _> = self
            .tables
            .iter()
            .map(|t| {
                let mut value = json!({"rows": t.rows, "version": t.version, "source": t.source});
                if let Some((table, _)) = KEPT.iter().find(|k| k.1 == t.name) {
                    value["role"] = format!("The table {table} of LIME").into();
                }
                (t.name.clone(), value)
            })
            .collect();
        let value = json!({
            "format": FORMAT,
            "kind": KIND,
            "product": self.product,
            "platform": self.platform,
            "version": self.version,
            "created": self.created,
            "database": {"path": self.database, "schema": self.schema, "version": self.schema_version, "ngram_schema": self.ngram_schema, "ngram_data": self.ngram_data},
            "model": if self.model { "included" } else { "left out" },
            "converter": self.converter,
            "tables": tables,
            "files": files,
        });
        serde_json::to_vec_pretty(&value).unwrap_or_default()
    }

    pub fn read(package: &Reader) -> Result<Self> {
        let Some(entry) = package.entries.iter().find(|e| e.name == MANIFEST) else {
            return fail(Code::NotBackup, MANIFEST);
        };
        if entry.size > MAX_MANIFEST {
            return fail(Code::TooLarge, MANIFEST);
        }
        let mut data = Vec::new();
        package.extract(entry, &mut data)?;
        let Ok(root) = serde_json::from_slice::<Value>(&data) else {
            return fail(Code::Damaged, MANIFEST);
        };
        if root["kind"].as_str() != Some(KIND) {
            return fail(Code::NotBackup, "kind");
        }
        // Check the version first, because a newer version can change the other fields.
        match root["format"].as_u64() {
            Some(1 | FORMAT) => {}
            Some(n) if n > FORMAT => return fail(Code::Newer, "format"),
            _ => return fail(Code::Damaged, "format"),
        }
        let text = |value: &Value, name: &str| match value[name].as_str() {
            Some(text) => Ok(text.to_string()),
            None => fail(Code::Damaged, name),
        };
        let mut files = Vec::new();
        for file in root["files"].as_array().map_or(&[][..], Vec::as_slice) {
            files.push(Item {
                path: text(file, "path")?,
                role: text(file, "role")?,
                size: file["size"].as_u64().unwrap_or(u64::MAX),
                sha256: text(file, "sha256")?,
            });
        }
        let database = &root["database"];
        let number = |value: &Value| value.as_i64().and_then(|n| n.try_into().ok()).unwrap_or(0);
        let optional = |value: &Value| value.as_str().unwrap_or("").to_string();
        let mut tables = Vec::new();
        for (name, table) in root["tables"].as_object().into_iter().flatten() {
            tables.push(Table {
                name: name.clone(),
                rows: number(&table["rows"]),
                version: optional(&table["version"]),
                source: optional(&table["source"]),
            });
        }
        let result = Self {
            product: text(&root, "product")?,
            platform: text(&root, "platform")?,
            version: text(&root, "version")?,
            created: text(&root, "created")?,
            database: text(database, "path")?,
            schema: text(database, "schema")?,
            schema_version: number(&database["version"]),
            ngram_schema: number(&database["ngram_schema"]),
            ngram_data: number(&database["ngram_data"]),
            // A package of format 1 always contains the model.
            model: root["model"].as_str() != Some("left out"),
            converter: optional(&root["converter"]),
            tables,
            files,
        };
        // The list and the ZIP file must have the same files. A role can occur one time.
        let (mut paths, mut roles) = (HashSet::new(), HashSet::new());
        for file in &result.files {
            let found = package.entries.iter().any(|e| e.name == file.path && e.size == file.size);
            if !found || !paths.insert(&file.path) || !roles.insert(&file.role) {
                return fail(Code::Damaged, &file.path);
            }
        }
        if paths.contains(&MANIFEST.to_string()) || paths.len() + 1 != package.entries.len() {
            return fail(Code::Damaged, MANIFEST);
        }
        // The safety copy of a computer without a database has the tables and the settings, and an empty path here. Only DIME
        // makes such a package.
        if (result.product == LIME || !result.database.is_empty()) && !paths.contains(&result.database) {
            return fail(Code::Damaged, "database");
        }
        Ok(result)
    }
}
