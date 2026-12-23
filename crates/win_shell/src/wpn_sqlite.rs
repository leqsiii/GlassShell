//! Pure-Rust, zero-dependency, read-only SQLite 3 + WAL reader for Windows `wpndatabase.db`
//! plus full Toast XML parser.
//!
//! Architectural guarantees:
//! - Zero external DLLs (no `sqlite3.dll`) and zero sidecar processes.
//! - Opens `wpndatabase.db`, `wpndatabase.db-wal`, and `wpndatabase.db-shm` with shared read
//!   (`FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE`) so `WpnUserService` is never blocked.
//! - Applies committed WAL transactions (verified by salt, cumulative checksum, commit frame, and
//!   optional `-shm` `mxFrame` validation) in memory and drops all raw page buffers before returning
//!   (zero persistent DB memory).

use std::collections::{HashMap, HashSet};
use std::fs::OpenOptions;
use std::io::Read;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;

const FILE_SHARE_ALL: u32 = 0x0000_0001 | 0x0000_0002 | 0x0000_0004;
const MAX_WPN_FILE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_RECORD_PAYLOAD_BYTES: usize = 512 * 1024;
/// Hard safety cap on Toast XML payload size (`<= 128 KiB`).
pub const MAX_TOAST_XML_BYTES: usize = 128 * 1024;
/// Hard safety cap on Toast XML element nesting depth.
pub const MAX_XML_NESTING_DEPTH: usize = 32;
const MAX_BTREE_DEPTH: usize = 32;
const MAX_TABLE_ROWS: usize = 32_768;

/// Raw toast notification row extracted from `wpndatabase.db` + `wpndatabase.db-wal`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WpnRawNotification {
    pub id: u32,
    pub order: i64,
    pub handler_id: i64,
    pub aumid: String,
    pub handler_type: String,
    pub notif_type: String,
    pub payload_xml: String,
    pub tag: String,
    pub group: String,
    pub arrival_filetime: i64,
    pub expiry_filetime: i64,
}

/// Parsed fields from a Windows Toast XML payload (all templates including `ToastGeneric`
/// and nested `<group><subgroup><text>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedToastXml {
    pub header_title: Option<String>,
    pub title: String,
    pub body: String,
    pub attribution: Option<String>,
    pub image_src: Option<String>,
    pub launch: Option<String>,
    /// Has buttons or inputs, or is an alarm, call or reminder: a banner cannot replace it.
    pub interactive: bool,
}

#[derive(Debug, Clone)]
enum SqliteVal {
    Null,
    Int(i64),
    Float,
    Blob(Vec<u8>),
    Text(String),
}

impl SqliteVal {
    fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(v) => Some(*v),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            Self::Text(s) => Some(s.as_str()),
            _ => None,
        }
    }

    fn into_utf8_string(self) -> Option<String> {
        match self {
            Self::Text(s) => Some(s),
            Self::Blob(b) => decode_xml_bytes(&b),
            _ => None,
        }
    }
}

fn decode_xml_bytes(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() || bytes.len() > MAX_TOAST_XML_BYTES {
        return None;
    }
    // Strip trailing NUL bytes sometimes present in WPN BLOB payloads.
    let mut trimmed = bytes;
    while trimmed.last() == Some(&0) && trimmed.len() >= 2 && trimmed[trimmed.len() - 2] != 0 {
        trimmed = &trimmed[..trimmed.len() - 1];
    }
    if trimmed.starts_with(&[0xFF, 0xFE]) && trimmed.len() >= 4 {
        let words: Vec<u16> = trimmed[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .take_while(|&u| u != 0)
            .collect();
        return Some(String::from_utf16_lossy(&words));
    }
    if trimmed.starts_with(&[0xFE, 0xFF]) && trimmed.len() >= 4 {
        let words: Vec<u16> = trimmed[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_be_bytes(*c))
            .take_while(|&u| u != 0)
            .collect();
        return Some(String::from_utf16_lossy(&words));
    }
    // Detect BOM-less UTF-16LE XML (`<\0t\0o\0a\0s\0t\0`).
    if trimmed.len() >= 6 && trimmed[0] == b'<' && trimmed[1] == 0 && trimmed[3] == 0 {
        let words: Vec<u16> = trimmed
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .take_while(|&u| u != 0)
            .collect();
        return Some(String::from_utf16_lossy(&words));
    }
    let s = String::from_utf8_lossy(trimmed);
    let s = s.trim_start_matches('\u{FEFF}').trim_end_matches('\0');
    if s.is_empty() {
        None
    } else {
        Some(s.to_string())
    }
}

fn read_shared_file(path: &Path, max_bytes: u64) -> Result<Vec<u8>, std::io::Error> {
    let mut file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_ALL)
        .open(path)?;
    let len = file.metadata()?.len();
    if len > max_bytes {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("file exceeds {max_bytes} byte safety limit ({len} bytes)"),
        ));
    }
    let mut buf = Vec::with_capacity(len as usize);
    file.read_to_end(&mut buf)?;
    Ok(buf)
}

/// Reads and parses all toast rows from `%LOCALAPPDATA%\Microsoft\Windows\Notifications`
/// (`wpndatabase.db` + `wpndatabase.db-wal` + optional `wpndatabase.db-shm`).
///
/// Retries once after 25 ms if a concurrent Windows WAL checkpoint causes a transient mismatch.
pub fn read_wpn_notifications_from_dir(dir: &Path) -> Result<Vec<WpnRawNotification>, String> {
    let db_path = dir.join("wpndatabase.db");
    let wal_path = dir.join("wpndatabase.db-wal");
    let shm_path = dir.join("wpndatabase.db-shm");

    let mut last_err = String::new();
    for attempt in 0..2 {
        let db = match read_shared_file(&db_path, MAX_WPN_FILE_BYTES) {
            Ok(b) => b,
            Err(e) => return Err(format!("Cannot open wpndatabase.db: {e}")),
        };
        let wal = match read_shared_file(&wal_path, MAX_WPN_FILE_BYTES) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(_) => Vec::new(),
        };
        let shm = read_shared_file(&shm_path, 4096).unwrap_or_default();
        match parse_wpn_sqlite_bytes(&db, &wal, &shm) {
            Ok(rows) => return Ok(rows),
            Err(e) => {
                last_err = e;
                if attempt == 0 {
                    std::thread::sleep(std::time::Duration::from_millis(25));
                }
            }
        }
    }
    Err(last_err)
}

/// Computes the SQLite 3 WAL checksum over an 8-byte-aligned slice.
pub fn wal_checksum(data: &[u8], init: (u32, u32), big_endian: bool) -> (u32, u32) {
    let (mut s0, mut s1) = init;
    for chunk in data.as_chunks::<8>().0 {
        let x0 = if big_endian {
            u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]])
        } else {
            u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]])
        };
        let x1 = if big_endian {
            u32::from_be_bytes([chunk[4], chunk[5], chunk[6], chunk[7]])
        } else {
            u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]])
        };
        s0 = s0.wrapping_add(x0).wrapping_add(s1);
        s1 = s1.wrapping_add(x1).wrapping_add(s0);
    }
    (s0, s1)
}

fn read_shm_mx_frame(shm: &[u8], wal_salt: &[u8]) -> Option<usize> {
    if shm.len() < 96 || wal_salt.len() != 8 {
        return None;
    }
    if shm[0..48] != shm[48..96] {
        return None;
    }
    let ver = u32::from_le_bytes([shm[0], shm[1], shm[2], shm[3]]);
    let is_init = shm[12];
    if ver != 3_007_000 || is_init != 1 {
        return None;
    }
    if &shm[32..40] != wal_salt {
        return None;
    }
    let mx = u32::from_le_bytes([shm[16], shm[17], shm[18], shm[19]]) as usize;
    Some(mx)
}

struct SqliteSnapshot<'a> {
    db: &'a [u8],
    wal: &'a [u8],
    wal_pages: HashMap<u32, usize>,
    page_size: usize,
    usable_size: usize,
    text_encoding: u32,
}

impl<'a> SqliteSnapshot<'a> {
    fn open(db: &'a [u8], wal: &'a [u8], shm: &'a [u8]) -> Result<Self, String> {
        if db.len() < 100 || &db[0..16] != b"SQLite format 3\0" {
            return Err("Invalid SQLite 3 database header".to_string());
        }
        let raw_ps = u16::from_be_bytes([db[16], db[17]]) as usize;
        let page_size = if raw_ps == 1 { 65_536 } else { raw_ps };
        if !(512..=65_536).contains(&page_size) || !page_size.is_power_of_two() {
            return Err(format!("Unsupported SQLite page size: {page_size}"));
        }
        let reserved = db[20] as usize;
        let usable_size = page_size.saturating_sub(reserved);
        if usable_size < 480 {
            return Err("Invalid SQLite usable page size".to_string());
        }
        let text_encoding = u32::from_be_bytes([db[56], db[57], db[58], db[59]]);

        let mut wal_pages: HashMap<u32, usize> = HashMap::new();
        if wal.len() >= 32 {
            let magic = u32::from_be_bytes([wal[0], wal[1], wal[2], wal[3]]);
            let big_endian = match magic {
                0x377F_0682 => Some(false),
                0x377F_0683 => Some(true),
                _ => None,
            };
            if let Some(be) = big_endian {
                let wal_ps = u32::from_be_bytes([wal[8], wal[9], wal[10], wal[11]]) as usize;
                let hdr_ck0 = u32::from_be_bytes([wal[24], wal[25], wal[26], wal[27]]);
                let hdr_ck1 = u32::from_be_bytes([wal[28], wal[29], wal[30], wal[31]]);
                let calc_hdr_ck = wal_checksum(&wal[0..24], (0, 0), be);
                if wal_ps == page_size && calc_hdr_ck == (hdr_ck0, hdr_ck1) {
                    let hdr_salt = &wal[16..24];
                    let mx_frame = read_shm_mx_frame(shm, hdr_salt);
                    if mx_frame != Some(0) {
                        let frame_len = 24 + page_size;
                        let mut ck = calc_hdr_ck;
                        let mut off = 32usize;
                        let mut frame_idx = 1usize;
                        let mut pending_tx: Vec<(u32, usize)> = Vec::new();
                        while off + frame_len <= wal.len() {
                            if let Some(max_f) = mx_frame {
                                if frame_idx > max_f {
                                    break;
                                }
                            }
                            if &wal[off + 8..off + 16] != hdr_salt {
                                break;
                            }
                            let pgno = u32::from_be_bytes([
                                wal[off],
                                wal[off + 1],
                                wal[off + 2],
                                wal[off + 3],
                            ]);
                            let db_size = u32::from_be_bytes([
                                wal[off + 4],
                                wal[off + 5],
                                wal[off + 6],
                                wal[off + 7],
                            ]);
                            let f_ck0 = u32::from_be_bytes([
                                wal[off + 16],
                                wal[off + 17],
                                wal[off + 18],
                                wal[off + 19],
                            ]);
                            let f_ck1 = u32::from_be_bytes([
                                wal[off + 20],
                                wal[off + 21],
                                wal[off + 22],
                                wal[off + 23],
                            ]);
                            let data_off = off + 24;
                            let next_ck = wal_checksum(&wal[off..off + 8], ck, be);
                            let next_ck =
                                wal_checksum(&wal[data_off..data_off + page_size], next_ck, be);
                            if next_ck != (f_ck0, f_ck1) {
                                break;
                            }
                            ck = next_ck;
                            if pgno > 0 {
                                pending_tx.push((pgno, data_off));
                            }
                            if db_size != 0 {
                                for (p, p_off) in pending_tx.drain(..) {
                                    wal_pages.insert(p, p_off);
                                }
                            }
                            off += frame_len;
                            frame_idx += 1;
                        }
                    }
                }
            }
        }

        Ok(Self {
            db,
            wal,
            wal_pages,
            page_size,
            usable_size,
            text_encoding,
        })
    }

    fn get_page(&self, pgno: u32) -> Option<&'a [u8]> {
        if pgno == 0 {
            return None;
        }
        if let Some(&wal_off) = self.wal_pages.get(&pgno) {
            return self.wal.get(wal_off..wal_off + self.page_size);
        }
        let start = (pgno as usize)
            .checked_sub(1)?
            .checked_mul(self.page_size)?;
        let end = start.checked_add(self.page_size)?;
        self.db.get(start..end)
    }

    fn scan_table(&self, root_page: u32) -> Result<Vec<(i64, Vec<SqliteVal>)>, String> {
        let mut rows = Vec::new();
        let mut visited = HashSet::new();
        self.scan_table_rec(root_page, 0, &mut visited, &mut rows)?;
        Ok(rows)
    }

    fn scan_table_rec(
        &self,
        pgno: u32,
        depth: usize,
        visited: &mut HashSet<u32>,
        rows: &mut Vec<(i64, Vec<SqliteVal>)>,
    ) -> Result<(), String> {
        if depth > MAX_BTREE_DEPTH || rows.len() >= MAX_TABLE_ROWS {
            return Ok(());
        }
        if !visited.insert(pgno) {
            return Err(format!("Cycle detected in SQLite B-tree at page {pgno}"));
        }
        let page = self
            .get_page(pgno)
            .ok_or_else(|| format!("Missing SQLite page {pgno}"))?;
        let hdr_off = if pgno == 1 { 100usize } else { 0usize };
        if hdr_off + 8 > page.len() {
            return Err(format!("Truncated SQLite B-tree header on page {pgno}"));
        }
        let page_type = page[hdr_off];
        let cell_count = u16::from_be_bytes([page[hdr_off + 3], page[hdr_off + 4]]) as usize;

        match page_type {
            0x05 => {
                // Interior table B-tree page (12-byte header)
                if hdr_off + 12 > page.len() {
                    return Err(format!("Truncated interior page {pgno}"));
                }
                let rightmost = u32::from_be_bytes([
                    page[hdr_off + 8],
                    page[hdr_off + 9],
                    page[hdr_off + 10],
                    page[hdr_off + 11],
                ]);
                let ptr_base = hdr_off + 12;
                for i in 0..cell_count {
                    let p_off = ptr_base + i * 2;
                    if p_off + 2 > page.len() {
                        break;
                    }
                    let cell_off = u16::from_be_bytes([page[p_off], page[p_off + 1]]) as usize;
                    if cell_off + 4 > page.len() {
                        continue;
                    }
                    let child = u32::from_be_bytes([
                        page[cell_off],
                        page[cell_off + 1],
                        page[cell_off + 2],
                        page[cell_off + 3],
                    ]);
                    self.scan_table_rec(child, depth + 1, visited, rows)?;
                    if rows.len() >= MAX_TABLE_ROWS {
                        return Ok(());
                    }
                }
                self.scan_table_rec(rightmost, depth + 1, visited, rows)?;
            }
            0x0D => {
                // Leaf table B-tree page (8-byte header)
                let ptr_base = hdr_off + 8;
                for i in 0..cell_count {
                    if rows.len() >= MAX_TABLE_ROWS {
                        break;
                    }
                    let p_off = ptr_base + i * 2;
                    if p_off + 2 > page.len() {
                        break;
                    }
                    let cell_off = u16::from_be_bytes([page[p_off], page[p_off + 1]]) as usize;
                    if let Some(row) = self.read_leaf_cell(page, cell_off) {
                        rows.push(row);
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn read_leaf_cell(&self, page: &[u8], cell_off: usize) -> Option<(i64, Vec<SqliteVal>)> {
        let slice = page.get(cell_off..)?;
        let (payload_len_i64, n1) = read_varint(slice)?;
        if payload_len_i64 <= 0 || payload_len_i64 as usize > MAX_RECORD_PAYLOAD_BYTES {
            return None;
        }
        let payload_len = payload_len_i64 as usize;
        let (rowid, n2) = read_varint(slice.get(n1..)?)?;
        let data_start = n1 + n2;

        let u = self.usable_size;
        let x = u.saturating_sub(35);
        let m = ((u.saturating_sub(12)) * 32 / 255).saturating_sub(23);

        let payload_cow: std::borrow::Cow<'_, [u8]> = if payload_len <= x {
            let inline = slice.get(data_start..data_start.checked_add(payload_len)?)?;
            std::borrow::Cow::Borrowed(inline)
        } else {
            let k = m + ((payload_len - m) % u.saturating_sub(4).max(1));
            let local_len = if k <= x { k } else { m };
            let inline = slice.get(data_start..data_start.checked_add(local_len)?)?;
            let ov_off = data_start + local_len;
            let ov_hdr = slice.get(ov_off..ov_off + 4)?;
            let mut next_pg = u32::from_be_bytes([ov_hdr[0], ov_hdr[1], ov_hdr[2], ov_hdr[3]]);

            let mut full = Vec::with_capacity(payload_len);
            full.extend_from_slice(inline);
            let mut seen_ov = HashSet::new();
            let chunk_cap = u.saturating_sub(4);
            while full.len() < payload_len && next_pg != 0 && seen_ov.insert(next_pg) {
                let ov_page = self.get_page(next_pg)?;
                if ov_page.len() < 4 {
                    break;
                }
                next_pg = u32::from_be_bytes([ov_page[0], ov_page[1], ov_page[2], ov_page[3]]);
                let need = (payload_len - full.len()).min(chunk_cap);
                let chunk = ov_page.get(4..4 + need)?;
                full.extend_from_slice(chunk);
            }
            if full.len() < payload_len {
                return None;
            }
            std::borrow::Cow::Owned(full)
        };

        let cols = decode_record(&payload_cow, self.text_encoding)?;
        Some((rowid, cols))
    }
}

fn read_varint(bytes: &[u8]) -> Option<(i64, usize)> {
    if bytes.is_empty() {
        return None;
    }
    let mut val: u64 = 0;
    for (i, &b) in bytes.iter().take(9).enumerate() {
        if i == 8 {
            val = (val << 8) | (b as u64);
            return Some((val as i64, 9));
        }
        val = (val << 7) | ((b & 0x7F) as u64);
        if (b & 0x80) == 0 {
            return Some((val as i64, i + 1));
        }
    }
    None
}

fn decode_record(payload: &[u8], text_encoding: u32) -> Option<Vec<SqliteVal>> {
    let (hdr_len_i64, mut hdr_pos) = read_varint(payload)?;
    if hdr_len_i64 <= 0 || hdr_len_i64 as usize > payload.len() {
        return None;
    }
    let hdr_len = hdr_len_i64 as usize;
    let mut serial_types: Vec<u64> = Vec::with_capacity(16);
    while hdr_pos < hdr_len {
        let (st, n) = read_varint(payload.get(hdr_pos..hdr_len)?)?;
        if st < 0 {
            return None;
        }
        serial_types.push(st as u64);
        hdr_pos += n;
    }

    let mut body_pos = hdr_len;
    let mut vals = Vec::with_capacity(serial_types.len());
    for st in serial_types {
        let val = match st {
            0 => SqliteVal::Null,
            1 => {
                let b = *payload.get(body_pos)?;
                body_pos += 1;
                SqliteVal::Int((b as i8) as i64)
            }
            2 => {
                let s = payload.get(body_pos..body_pos + 2)?;
                body_pos += 2;
                SqliteVal::Int(i16::from_be_bytes([s[0], s[1]]) as i64)
            }
            3 => {
                let s = payload.get(body_pos..body_pos + 3)?;
                body_pos += 3;
                let raw =
                    (((s[0] as i32) << 24) | ((s[1] as i32) << 16) | ((s[2] as i32) << 8)) >> 8;
                SqliteVal::Int(raw as i64)
            }
            4 => {
                let s = payload.get(body_pos..body_pos + 4)?;
                body_pos += 4;
                SqliteVal::Int(i32::from_be_bytes([s[0], s[1], s[2], s[3]]) as i64)
            }
            5 => {
                let s = payload.get(body_pos..body_pos + 6)?;
                body_pos += 6;
                let raw = (((s[0] as i64) << 56)
                    | ((s[1] as i64) << 48)
                    | ((s[2] as i64) << 40)
                    | ((s[3] as i64) << 32)
                    | ((s[4] as i64) << 24)
                    | ((s[5] as i64) << 16))
                    >> 16;
                SqliteVal::Int(raw)
            }
            6 => {
                let s = payload.get(body_pos..body_pos + 8)?;
                body_pos += 8;
                SqliteVal::Int(i64::from_be_bytes([
                    s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
                ]))
            }
            7 => {
                let _ = payload.get(body_pos..body_pos + 8)?;
                body_pos += 8;
                SqliteVal::Float
            }
            8 => SqliteVal::Int(0),
            9 => SqliteVal::Int(1),
            10 | 11 => SqliteVal::Null,
            n if n >= 12 && n % 2 == 0 => {
                let len = ((n - 12) / 2) as usize;
                let s = payload.get(body_pos..body_pos.checked_add(len)?)?;
                body_pos += len;
                SqliteVal::Blob(s.to_vec())
            }
            n => {
                let len = ((n - 13) / 2) as usize;
                let s = payload.get(body_pos..body_pos.checked_add(len)?)?;
                body_pos += len;
                let txt = match text_encoding {
                    2 => {
                        let words: Vec<u16> = s
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .map(|c| u16::from_le_bytes(*c))
                            .collect();
                        String::from_utf16_lossy(&words)
                    }
                    3 => {
                        let words: Vec<u16> = s
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .map(|c| u16::from_be_bytes(*c))
                            .collect();
                        String::from_utf16_lossy(&words)
                    }
                    _ => String::from_utf8_lossy(s).into_owned(),
                };
                SqliteVal::Text(txt)
            }
        };
        vals.push(val);
    }
    Some(vals)
}

/// Parses column names (lowercased) and identifies any `INTEGER PRIMARY KEY` alias column from
/// a `CREATE TABLE ... (...)` DDL string in `sqlite_master`.
fn parse_create_table_columns(sql: &str) -> (Vec<String>, Option<usize>) {
    let Some(open) = sql.find('(') else {
        return (Vec::new(), None);
    };
    let Some(close) = sql.rfind(')') else {
        return (Vec::new(), None);
    };
    if close <= open {
        return (Vec::new(), None);
    }
    let body = &sql[open + 1..close];
    let mut parts: Vec<&str> = Vec::new();
    let mut depth = 0i32;
    let mut in_quote: Option<char> = None;
    let mut start = 0usize;
    for (idx, ch) in body.char_indices() {
        if let Some(q) = in_quote {
            if ch == q || (q == '[' && ch == ']') {
                in_quote = None;
            }
            continue;
        }
        match ch {
            '\'' | '"' | '`' | '[' => in_quote = Some(ch),
            '(' => depth += 1,
            ')' => depth = (depth - 1).max(0),
            ',' if depth == 0 => {
                parts.push(&body[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    if start < body.len() {
        parts.push(&body[start..]);
    }

    let mut cols = Vec::new();
    let mut rowid_alias = None;
    for raw_part in parts {
        let trimmed = raw_part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let upper = trimmed.to_ascii_uppercase();
        if upper.starts_with("PRIMARY KEY")
            || upper.starts_with("FOREIGN KEY")
            || upper.starts_with("UNIQUE")
            || upper.starts_with("CHECK")
            || upper.starts_with("CONSTRAINT")
        {
            continue;
        }
        let col_name = extract_leading_sql_ident(trimmed);
        if col_name.is_empty() {
            continue;
        }
        let col_idx = cols.len();
        if upper.contains("INTEGER") && upper.contains("PRIMARY KEY") {
            rowid_alias = Some(col_idx);
        }
        cols.push(col_name.to_ascii_lowercase());
    }
    (cols, rowid_alias)
}

fn extract_leading_sql_ident(s: &str) -> String {
    let t = s.trim_start();
    if let Some(rest) = t.strip_prefix('[') {
        if let Some(end) = rest.find(']') {
            return rest[..end].to_string();
        }
    }
    if let Some(rest) = t.strip_prefix('"') {
        if let Some(end) = rest.find('"') {
            return rest[..end].to_string();
        }
    }
    if let Some(rest) = t.strip_prefix('`') {
        if let Some(end) = rest.find('`') {
            return rest[..end].to_string();
        }
    }
    t.split(|c: char| c.is_ascii_whitespace() || c == '(' || c == ',')
        .next()
        .unwrap_or("")
        .to_string()
}

/// Pure SQLite 3 + WAL parser extracting Windows toast notifications from raw `wpndatabase.db`,
/// `wpndatabase.db-wal`, and optional `wpndatabase.db-shm` bytes.
pub fn parse_wpn_sqlite_bytes(
    db: &[u8],
    wal: &[u8],
    shm: &[u8],
) -> Result<Vec<WpnRawNotification>, String> {
    let snap = SqliteSnapshot::open(db, wal, shm)?;
    let master_rows = snap.scan_table(1)?;

    let mut handler_table: Option<(u32, Vec<String>, Option<usize>)> = None;
    let mut notif_table: Option<(u32, Vec<String>, Option<usize>)> = None;

    for (_rowid, cols) in master_rows {
        if cols.len() < 5 {
            continue;
        }
        let obj_type = cols[0].as_str().unwrap_or("");
        if !obj_type.eq_ignore_ascii_case("table") {
            continue;
        }
        let name = cols[1].as_str().unwrap_or("");
        let root_page = cols[3].as_i64().unwrap_or(0);
        let sql = cols[4].as_str().unwrap_or("");
        if root_page <= 0 {
            continue;
        }
        if name.eq_ignore_ascii_case("NotificationHandler") {
            let (col_names, ipk) = parse_create_table_columns(sql);
            handler_table = Some((root_page as u32, col_names, ipk));
        } else if name.eq_ignore_ascii_case("Notification") {
            let (col_names, ipk) = parse_create_table_columns(sql);
            notif_table = Some((root_page as u32, col_names, ipk));
        }
    }

    let Some((notif_root, notif_cols, notif_ipk)) = notif_table else {
        return Err("Notification table not found in wpndatabase.db".to_string());
    };

    let mut handlers: HashMap<i64, (String, String)> = HashMap::new();
    if let Some((h_root, h_cols, h_ipk)) = handler_table {
        let idx_rec_id = h_cols.iter().position(|c| c == "recordid");
        let idx_primary_id = h_cols.iter().position(|c| c == "primaryid");
        let idx_type = h_cols.iter().position(|c| c == "handlertype");
        if let Ok(h_rows) = snap.scan_table(h_root) {
            for (rowid, cols) in h_rows {
                let rec_id = idx_rec_id
                    .and_then(|i| {
                        let v = cols.get(i)?;
                        match v {
                            SqliteVal::Null if h_ipk == Some(i) => Some(rowid),
                            _ => v.as_i64(),
                        }
                    })
                    .unwrap_or(rowid);
                let primary_id = idx_primary_id
                    .and_then(|i| cols.get(i)?.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let handler_type = idx_type
                    .and_then(|i| cols.get(i)?.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if !primary_id.is_empty() {
                    handlers.insert(rec_id, (primary_id, handler_type));
                }
            }
        }
    }

    let col_idx = |name: &str| notif_cols.iter().position(|c| c == name);
    let idx_order = col_idx("order");
    let idx_id = col_idx("id");
    let idx_handler_id = col_idx("handlerid");
    let idx_type = col_idx("type");
    let idx_payload = col_idx("payload");
    let idx_tag = col_idx("tag");
    let idx_group = col_idx("group");
    let idx_expiry = col_idx("expirytime");
    let idx_arrival = col_idx("arrivaltime");

    let raw_rows = snap.scan_table(notif_root)?;
    let mut out = Vec::with_capacity(raw_rows.len().min(64));
    for (rowid, mut cols) in raw_rows {
        let id_i64 = idx_id
            .and_then(|i| {
                let v = cols.get(i)?;
                match v {
                    SqliteVal::Null if notif_ipk == Some(i) => Some(rowid),
                    _ => v.as_i64(),
                }
            })
            .unwrap_or(rowid);
        let order = idx_order
            .and_then(|i| cols.get(i)?.as_i64())
            .unwrap_or(id_i64);
        let handler_id = idx_handler_id
            .and_then(|i| cols.get(i)?.as_i64())
            .unwrap_or(0);
        let notif_type = idx_type
            .and_then(|i| cols.get(i)?.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let tag = idx_tag
            .and_then(|i| cols.get(i)?.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let group = idx_group
            .and_then(|i| cols.get(i)?.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let arrival_filetime = idx_arrival.and_then(|i| cols.get(i)?.as_i64()).unwrap_or(0);
        let expiry_filetime = idx_expiry.and_then(|i| cols.get(i)?.as_i64()).unwrap_or(0);

        let payload_xml = idx_payload
            .and_then(|i| {
                if i < cols.len() {
                    let val = std::mem::replace(&mut cols[i], SqliteVal::Null);
                    val.into_utf8_string()
                } else {
                    None
                }
            })
            .unwrap_or_default();

        if payload_xml.is_empty() {
            continue;
        }
        let type_l = notif_type.to_ascii_lowercase();
        let is_toast = type_l == "toast"
            || type_l.starts_with("toast:")
            || (type_l.is_empty() && payload_xml.to_ascii_lowercase().contains("<toast"));
        if !is_toast {
            continue;
        }

        let (aumid, handler_type) = handlers.get(&handler_id).cloned().unwrap_or_default();

        let id = u32::try_from(id_i64).unwrap_or((id_i64 & 0xFFFF_FFFF) as u32);
        out.push(WpnRawNotification {
            id,
            order,
            handler_id,
            aumid,
            handler_type,
            notif_type,
            payload_xml,
            tag,
            group,
            arrival_filetime,
            expiry_filetime,
        });
    }

    Ok(out)
}

/// Decodes XML entities (`&amp;`, `&lt;`, `&gt;`, `&quot;`, `&apos;`, `&#123;`, `&#x1F514;`).
pub fn decode_xml_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';') {
            let entity = &after[..semi];
            let decoded: Option<char> = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                s if s.starts_with("#x") || s.starts_with("#X") => u32::from_str_radix(&s[2..], 16)
                    .ok()
                    .and_then(char::from_u32),
                s if s.starts_with('#') => s[1..].parse::<u32>().ok().and_then(char::from_u32),
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

fn extract_xml_attr(attrs: &str, name: &str) -> Option<String> {
    let bytes = attrs.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
            i += 1;
        }
        let k_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'>'
        {
            i += 1;
        }
        let key = &attrs[k_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let quote = bytes[i];
                i += 1;
                let v_start = i;
                while i < bytes.len() && bytes[i] != quote {
                    i += 1;
                }
                let val = &attrs[v_start..i];
                if i < bytes.len() {
                    i += 1;
                }
                if key.eq_ignore_ascii_case(name) {
                    return Some(decode_xml_entities(val));
                }
            }
        } else {
            i += 1;
        }
    }
    None
}

/// Parses a Windows Toast XML payload across `ToastGeneric`, legacy `ToastText*`/`ToastImageAndText*`,
/// nested `<group><subgroup><text>`, `<header title="...">`, `<text placement="attribution">`,
/// `<image src="...">`, CDATA sections, and XML entities.
pub fn parse_toast_xml(xml: &str) -> Option<ParsedToastXml> {
    if xml.len() > MAX_TOAST_XML_BYTES {
        return None;
    }
    let src = xml.trim_start_matches('\u{FEFF}').trim();
    if src.is_empty() || src.len() > MAX_TOAST_XML_BYTES {
        return None;
    }

    let mut header_title: Option<String> = None;
    let mut texts: Vec<String> = Vec::new();
    let mut attribution: Option<String> = None;
    let mut app_logo_src: Option<String> = None;
    let mut hero_src: Option<String> = None;
    let mut fallback_img_src: Option<String> = None;
    let mut launch: Option<String> = None;
    let mut interactive = false;
    let mut depth: usize = 0;

    let mut i = 0usize;
    let len = src.len();
    while i < len {
        let Some(rel_lt) = src[i..].find('<') else {
            break;
        };
        i += rel_lt;
        if src[i..].starts_with("<!--") {
            if let Some(end) = src[i + 4..].find("-->") {
                i = i + 4 + end + 3;
                continue;
            }
            break;
        }
        if src[i..].starts_with("<![CDATA[") {
            if let Some(end) = src[i + 9..].find("]]>") {
                i = i + 9 + end + 3;
                continue;
            }
            break;
        }
        if src[i..].starts_with("<?") {
            if let Some(end) = src[i + 2..].find("?>") {
                i = i + 2 + end + 2;
                continue;
            }
            break;
        }

        // Find closing `>` respecting attribute quotes.
        let tag_start = i + 1;
        let mut j = tag_start;
        let mut quote: Option<u8> = None;
        let bytes = src.as_bytes();
        while j < len {
            let b = bytes[j];
            if let Some(q) = quote {
                if b == q {
                    quote = None;
                }
            } else if b == b'"' || b == b'\'' {
                quote = Some(b);
            } else if b == b'>' {
                break;
            }
            j += 1;
        }
        if j >= len {
            break;
        }

        let raw_tag = src[tag_start..j].trim();
        let next_pos = j + 1;
        if raw_tag.is_empty() {
            i = next_pos;
            continue;
        }
        if raw_tag.starts_with('/') {
            depth = depth.saturating_sub(1);
            i = next_pos;
            continue;
        }
        let self_closing = raw_tag.ends_with('/');
        if !self_closing {
            depth = depth.saturating_add(1);
            if depth > MAX_XML_NESTING_DEPTH {
                return None;
            }
        }
        let tag_clean = raw_tag.trim_end_matches('/').trim();
        let (tag_name_full, attrs) = match tag_clean.find(|c: char| c.is_ascii_whitespace()) {
            Some(sp) => (&tag_clean[..sp], tag_clean[sp..].trim()),
            None => (tag_clean, ""),
        };
        // Strip optional XML namespace prefix (e.g. `toast:text` -> `text`).
        let tag_name = tag_name_full.rsplit(':').next().unwrap_or(tag_name_full);

        if tag_name.eq_ignore_ascii_case("input") {
            interactive = true;
        } else if tag_name.eq_ignore_ascii_case("action") {
            // Context-menu entries are not buttons on the popup.
            interactive |= !extract_xml_attr(attrs, "placement")
                .is_some_and(|v| v.eq_ignore_ascii_case("contextMenu"));
        } else if tag_name.eq_ignore_ascii_case("actions") {
            interactive |= extract_xml_attr(attrs, "hint-systemCommands").is_some();
        }

        if tag_name.eq_ignore_ascii_case("toast") {
            interactive |= extract_xml_attr(attrs, "scenario").is_some_and(|v| {
                ["alarm", "incomingCall", "reminder"]
                    .iter()
                    .any(|k| v.trim().eq_ignore_ascii_case(k))
            });
            if launch.is_none() {
                if let Some(l) = extract_xml_attr(attrs, "launch") {
                    let trimmed = l.trim();
                    if !trimmed.is_empty() {
                        launch = Some(trimmed.to_string());
                    }
                }
            }
            i = next_pos;
            continue;
        }

        if tag_name.eq_ignore_ascii_case("header") {
            if header_title.is_none() {
                if let Some(t) = extract_xml_attr(attrs, "title") {
                    let trimmed = t.trim();
                    if !trimmed.is_empty() {
                        header_title = Some(trimmed.to_string());
                    }
                }
            }
            i = next_pos;
            continue;
        }

        if tag_name.eq_ignore_ascii_case("image") {
            if let Some(img_src) = extract_xml_attr(attrs, "src") {
                let s = img_src.trim();
                if !s.is_empty() {
                    let placement = extract_xml_attr(attrs, "placement")
                        .unwrap_or_default()
                        .to_ascii_lowercase();
                    if placement == "applogooverride" && app_logo_src.is_none() {
                        app_logo_src = Some(s.to_string());
                    } else if placement == "hero" && hero_src.is_none() {
                        hero_src = Some(s.to_string());
                    } else if fallback_img_src.is_none() {
                        fallback_img_src = Some(s.to_string());
                    }
                }
            }
            i = next_pos;
            continue;
        }

        if tag_name.eq_ignore_ascii_case("text") && !self_closing {
            let placement = extract_xml_attr(attrs, "placement")
                .unwrap_or_default()
                .to_ascii_lowercase();
            // Collect text content (including CDATA) up to `</text>` (case-insensitive).
            let mut content = String::new();
            let mut k = next_pos;
            while k < len {
                if src[k..].starts_with("<![CDATA[") {
                    if let Some(cd_end) = src[k + 9..].find("]]>") {
                        content.push_str(&src[k + 9..k + 9 + cd_end]);
                        k = k + 9 + cd_end + 3;
                        continue;
                    }
                }
                if bytes[k] == b'<' {
                    if let Some(end_gt) = src[k..].find('>') {
                        let inner = src[k + 1..k + end_gt].trim();
                        if let Some(close_name) = inner.strip_prefix('/') {
                            let bare = close_name.trim().rsplit(':').next().unwrap_or("");
                            if bare.eq_ignore_ascii_case("text") {
                                depth = depth.saturating_sub(1);
                                k = k + end_gt + 1;
                                break;
                            }
                        }
                        k = k + end_gt + 1;
                        continue;
                    }
                }
                let next_lt = src[k..].find('<').map(|o| k + o).unwrap_or(len);
                content.push_str(&decode_xml_entities(&src[k..next_lt]));
                k = next_lt;
            }
            let cleaned: String = content.split_whitespace().collect::<Vec<_>>().join(" ");
            if !cleaned.is_empty() {
                if placement == "attribution" {
                    if attribution.is_none() {
                        attribution = Some(cleaned);
                    }
                } else {
                    texts.push(cleaned);
                }
            }
            i = k;
            continue;
        }

        i = next_pos;
    }

    if texts.is_empty() && header_title.is_none() {
        return None;
    }
    let (title, body) = if texts.is_empty() {
        (header_title.clone().unwrap_or_default(), String::new())
    } else if texts.len() == 1 {
        (texts[0].clone(), String::new())
    } else {
        (texts[0].clone(), texts[1..].join(" · "))
    };
    let image_src = app_logo_src.or(hero_src).or(fallback_img_src);

    Some(ParsedToastXml {
        header_title,
        title,
        body,
        attribution,
        image_src,
        launch,
        interactive,
    })
}

/// Extracts a clean lowercase hostname/domain from a browser notification's `attribution`
/// string (e.g. `"via github.com"`, `"https://mail.google.com/mail"`, `"web.telegram.org"`).
pub fn extract_site_domain_from_attribution(attribution: &str) -> Option<String> {
    let mut s = attribution.trim();
    if s.is_empty() {
        return None;
    }
    for prefix in ["via ", "from ", "от ", "від ", "par ", "von "] {
        let head = s.get(..prefix.len());
        if s.len() > prefix.len() && head.is_some_and(|h| h.eq_ignore_ascii_case(prefix)) {
            s = s[prefix.len()..].trim_start();
        }
    }
    for scheme in ["https://", "http://"] {
        let head = s.get(..scheme.len());
        if s.len() > scheme.len() && head.is_some_and(|h| h.eq_ignore_ascii_case(scheme)) {
            s = &s[scheme.len()..];
        }
    }
    let host_port = s
        .split(['/', '?', '#', ' '])
        .next()
        .unwrap_or("")
        .trim_end_matches('.');
    let host = host_port.split(':').next().unwrap_or("").trim();
    let host = host.strip_prefix("www.").unwrap_or(host);
    if host.len() < 4 || !host.contains('.') || host.starts_with('.') || host.ends_with('.') {
        return None;
    }
    if host
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    {
        Some(host.to_ascii_lowercase())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_varint(mut v: u64, out: &mut Vec<u8>) {
        let mut buf = [0u8; 9];
        let mut n = 0usize;
        buf[n] = (v & 0x7F) as u8;
        n += 1;
        v >>= 7;
        while v > 0 && n < 9 {
            buf[n] = ((v & 0x7F) as u8) | 0x80;
            n += 1;
            v >>= 7;
        }
        for i in (0..n).rev() {
            out.push(buf[i]);
        }
    }

    fn encode_record(fields: &[SqliteVal]) -> Vec<u8> {
        let mut hdr_body = Vec::new();
        let mut body = Vec::new();
        for f in fields {
            match f {
                SqliteVal::Null => encode_varint(0, &mut hdr_body),
                SqliteVal::Int(0) => encode_varint(8, &mut hdr_body),
                SqliteVal::Int(1) => encode_varint(9, &mut hdr_body),
                SqliteVal::Int(v) => {
                    encode_varint(6, &mut hdr_body);
                    body.extend_from_slice(&v.to_be_bytes());
                }
                SqliteVal::Float => {
                    encode_varint(7, &mut hdr_body);
                    body.extend_from_slice(&0.0_f64.to_be_bytes());
                }
                SqliteVal::Blob(b) => {
                    encode_varint((b.len() as u64) * 2 + 12, &mut hdr_body);
                    body.extend_from_slice(b);
                }
                SqliteVal::Text(s) => {
                    encode_varint((s.len() as u64) * 2 + 13, &mut hdr_body);
                    body.extend_from_slice(s.as_bytes());
                }
            }
        }
        let mut hdr_size = hdr_body.len() + 1;
        if hdr_size >= 128 {
            hdr_size += 1;
        }
        let mut rec = Vec::new();
        encode_varint(hdr_size as u64, &mut rec);
        rec.extend_from_slice(&hdr_body);
        rec.extend_from_slice(&body);
        rec
    }

    fn build_leaf_page(page_size: usize, is_page_one: bool, cells: &[(i64, Vec<u8>)]) -> Vec<u8> {
        let mut page = vec![0u8; page_size];
        let hdr_off = if is_page_one {
            page[0..16].copy_from_slice(b"SQLite format 3\0");
            page[16..18].copy_from_slice(&(page_size as u16).to_be_bytes());
            page[18] = 2; // WAL write version
            page[19] = 2; // WAL read version
            page[56..60].copy_from_slice(&1u32.to_be_bytes()); // UTF-8
            100
        } else {
            0
        };
        page[hdr_off] = 0x0D; // leaf table
        page[hdr_off + 3..hdr_off + 5].copy_from_slice(&(cells.len() as u16).to_be_bytes());

        let mut content_pos = page_size;
        for (idx, (rowid, payload)) in cells.iter().enumerate() {
            let mut cell = Vec::new();
            encode_varint(payload.len() as u64, &mut cell);
            encode_varint(*rowid as u64, &mut cell);
            cell.extend_from_slice(payload);
            content_pos -= cell.len();
            page[content_pos..content_pos + cell.len()].copy_from_slice(&cell);
            let p_off = hdr_off + 8 + idx * 2;
            page[p_off..p_off + 2].copy_from_slice(&(content_pos as u16).to_be_bytes());
        }
        page[hdr_off + 5..hdr_off + 7].copy_from_slice(&(content_pos as u16).to_be_bytes());
        page
    }

    #[test]
    fn toasts_needing_their_own_buttons_are_flagged() {
        let parse = |attrs: &str, extra: &str| {
            let xml = format!(
                "<toast {attrs}><visual><binding template=\"ToastGeneric\"><text>T</text></binding></visual>{extra}</toast>"
            );
            parse_toast_xml(&xml).expect("toast XML").interactive
        };
        assert!(!parse("", ""));
        assert!(!parse("scenario=\"default\"", ""));
        for scenario in ["alarm", "incomingCall", "reminder"] {
            assert!(parse(&format!("scenario=\"{scenario}\""), ""));
        }
        assert!(parse(
            "",
            "<actions><action content=\"OK\" arguments=\"a\"/></actions>"
        ));
        assert!(parse(
            "",
            "<actions><input id=\"reply\" type=\"text\"/></actions>"
        ));
        assert!(parse(
            "",
            "<actions hint-systemCommands=\"SnoozeAndDismiss\"/>"
        ));
        assert!(!parse(
            "",
            "<actions><action placement=\"contextMenu\" content=\"Mute\" arguments=\"m\"/></actions>"
        ));
    }

    #[test]
    fn parses_wpn_sqlite_with_committed_wal_and_ignores_uncommitted_wal_frames() {
        let ps = 4096usize;

        // Page 1: sqlite_master declaring NotificationHandler (page 2) & Notification (page 3).
        let sql_handler = "CREATE TABLE [NotificationHandler] ([RecordId] INTEGER PRIMARY KEY, [PrimaryId] TEXT, [HandlerType] TEXT)";
        let sql_notif = "CREATE TABLE [Notification] ([Order] INTEGER, [Id] INTEGER PRIMARY KEY, [HandlerId] INTEGER, [Type] TEXT, [Payload] BLOB, [Tag] TEXT, [Group] TEXT, [ExpiryTime] INTEGER, [ArrivalTime] INTEGER)";
        let p1 = build_leaf_page(
            ps,
            true,
            &[
                (
                    1,
                    encode_record(&[
                        SqliteVal::Text("table".into()),
                        SqliteVal::Text("NotificationHandler".into()),
                        SqliteVal::Text("NotificationHandler".into()),
                        SqliteVal::Int(2),
                        SqliteVal::Text(sql_handler.into()),
                    ]),
                ),
                (
                    2,
                    encode_record(&[
                        SqliteVal::Text("table".into()),
                        SqliteVal::Text("Notification".into()),
                        SqliteVal::Text("Notification".into()),
                        SqliteVal::Int(3),
                        SqliteVal::Text(sql_notif.into()),
                    ]),
                ),
            ],
        );

        // Page 2: NotificationHandler rows (RecordId stored as Null -> aliased to rowid!).
        let p2 = build_leaf_page(
            ps,
            false,
            &[
                (
                    10,
                    encode_record(&[
                        SqliteVal::Null,
                        SqliteVal::Text("TelegramDesktop.TelegramDesktop_t4vj0pshhgkwm!App".into()),
                        SqliteVal::Text("app:desktop".into()),
                    ]),
                ),
                (
                    11,
                    encode_record(&[
                        SqliteVal::Null,
                        SqliteVal::Text("MSEdge".into()),
                        SqliteVal::Text("app:desktop".into()),
                    ]),
                ),
            ],
        );

        // Page 3 (base DB): 1 old Telegram notification (Id = 100).
        let xml_old = r#"<toast><visual><binding template="ToastGeneric"><text>Alice</text><text>Old message</text></binding></visual></toast>"#;
        let p3_base = build_leaf_page(
            ps,
            false,
            &[(
                100,
                encode_record(&[
                    SqliteVal::Int(1),
                    SqliteVal::Null,
                    SqliteVal::Int(10),
                    SqliteVal::Text("toast".into()),
                    SqliteVal::Blob(xml_old.as_bytes().to_vec()),
                    SqliteVal::Text("t1".into()),
                    SqliteVal::Text("g1".into()),
                    SqliteVal::Int(0),
                    SqliteVal::Int(133_500_000_000_000_000),
                ]),
            )],
        );

        let mut db = Vec::with_capacity(ps * 3);
        db.extend_from_slice(&p1);
        db.extend_from_slice(&p2);
        db.extend_from_slice(&p3_base);

        // Build WAL committing updated Page 3 (adds live Edge notification Id = 101)
        // PLUS a trailing uncommitted frame (Id = 999) that must be ignored!
        let xml_new = r#"<toast><visual><binding template="ToastGeneric"><text>PR Merged</text><group><subgroup><text>Build &amp; tests passed &#x2705;</text></subgroup></group><text placement="attribution">via github.com</text></binding></visual></toast>"#;
        let p3_wal_committed = build_leaf_page(
            ps,
            false,
            &[
                (
                    100,
                    encode_record(&[
                        SqliteVal::Int(1),
                        SqliteVal::Null,
                        SqliteVal::Int(10),
                        SqliteVal::Text("toast".into()),
                        SqliteVal::Blob(xml_old.as_bytes().to_vec()),
                        SqliteVal::Text("t1".into()),
                        SqliteVal::Text("g1".into()),
                        SqliteVal::Int(0),
                        SqliteVal::Int(133_500_000_000_000_000),
                    ]),
                ),
                (
                    101,
                    encode_record(&[
                        SqliteVal::Int(2),
                        SqliteVal::Null,
                        SqliteVal::Int(11),
                        SqliteVal::Text("toast".into()),
                        SqliteVal::Blob(xml_new.as_bytes().to_vec()),
                        SqliteVal::Text("t2".into()),
                        SqliteVal::Text("g2".into()),
                        SqliteVal::Int(0),
                        SqliteVal::Int(133_500_001_000_000_000),
                    ]),
                ),
            ],
        );
        let p3_wal_uncommitted = build_leaf_page(
            ps,
            false,
            &[(
                999,
                encode_record(&[
                    SqliteVal::Int(3),
                    SqliteVal::Null,
                    SqliteVal::Int(10),
                    SqliteVal::Text("toast".into()),
                    SqliteVal::Blob(b"<toast><visual><binding><text>Uncommitted</text></binding></visual></toast>".to_vec()),
                    SqliteVal::Text("".into()),
                    SqliteVal::Text("".into()),
                    SqliteVal::Int(0),
                    SqliteVal::Int(133_500_002_000_000_000),
                ]),
            )],
        );

        let salt1: u32 = 0x1122_3344;
        let salt2: u32 = 0x5566_7788;
        let mut wal = Vec::new();
        wal.extend_from_slice(&0x377F_0682u32.to_be_bytes()); // LE checksum magic
        wal.extend_from_slice(&3_007_000u32.to_be_bytes());
        wal.extend_from_slice(&(ps as u32).to_be_bytes());
        wal.extend_from_slice(&1u32.to_be_bytes());
        wal.extend_from_slice(&salt1.to_be_bytes());
        wal.extend_from_slice(&salt2.to_be_bytes());
        let hdr_ck = wal_checksum(&wal[0..24], (0, 0), false);
        wal.extend_from_slice(&hdr_ck.0.to_be_bytes());
        wal.extend_from_slice(&hdr_ck.1.to_be_bytes());

        let append_frame = |wal: &mut Vec<u8>,
                            ck: (u32, u32),
                            pgno: u32,
                            db_size: u32,
                            page: &[u8]|
         -> (u32, u32) {
            let mut fhdr = [0u8; 8];
            fhdr[0..4].copy_from_slice(&pgno.to_be_bytes());
            fhdr[4..8].copy_from_slice(&db_size.to_be_bytes());
            let ck1 = wal_checksum(&fhdr, ck, false);
            let ck2 = wal_checksum(page, ck1, false);
            wal.extend_from_slice(&fhdr);
            wal.extend_from_slice(&salt1.to_be_bytes());
            wal.extend_from_slice(&salt2.to_be_bytes());
            wal.extend_from_slice(&ck2.0.to_be_bytes());
            wal.extend_from_slice(&ck2.1.to_be_bytes());
            wal.extend_from_slice(page);
            ck2
        };

        // Frame 1: committed update to page 3 (db_size = 3)
        let ck = append_frame(&mut wal, hdr_ck, 3, 3, &p3_wal_committed);
        // Frame 2: uncommitted frame (db_size = 0) -> must NOT replace frame 1!
        let _ = append_frame(&mut wal, ck, 3, 0, &p3_wal_uncommitted);

        let rows =
            parse_wpn_sqlite_bytes(&db, &wal, &[]).expect("WAL-backed DB must parse cleanly");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, 100);
        assert!(rows[0].aumid.contains("TelegramDesktop"));
        assert_eq!(rows[1].id, 101);
        assert_eq!(rows[1].aumid, "MSEdge");

        let parsed = parse_toast_xml(&rows[1].payload_xml).expect("Toast XML must parse");
        assert_eq!(parsed.title, "PR Merged");
        assert_eq!(parsed.body, "Build & tests passed ✅");
        assert_eq!(parsed.attribution.as_deref(), Some("via github.com"));
        assert_eq!(
            extract_site_domain_from_attribution(parsed.attribution.as_deref().unwrap()),
            Some("github.com".to_string())
        );
    }

    #[test]
    fn toast_xml_parser_handles_nested_groups_legacy_templates_entities_and_images() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<toast launch="action=open">
  <header id="h1" title="Security Alert" arguments="" />
  <visual>
    <binding template="ToastGeneric">
      <image placement="appLogoOverride" src="file:///C:/Temp/icon.png" />
      <text>Quick &amp; Safe &lt;Check&gt;</text>
      <group>
        <subgroup>
          <text><![CDATA[Line 1 & raw <tag>]]></text>
          <text>Line 2 &#8226; done</text>
        </subgroup>
      </group>
      <text placement="attribution">https://mail.google.com/mail/u/0</text>
    </binding>
  </visual>
</toast>"#;
        let parsed = parse_toast_xml(xml).expect("complex ToastGeneric XML must parse");
        assert_eq!(parsed.header_title.as_deref(), Some("Security Alert"));
        assert_eq!(parsed.title, "Quick & Safe <Check>");
        assert_eq!(parsed.body, "Line 1 & raw <tag> · Line 2 • done");
        assert_eq!(
            parsed.attribution.as_deref(),
            Some("https://mail.google.com/mail/u/0")
        );
        assert_eq!(
            extract_site_domain_from_attribution(parsed.attribution.as_deref().unwrap()),
            Some("mail.google.com".to_string())
        );
        assert_eq!(
            parsed.image_src.as_deref(),
            Some("file:///C:/Temp/icon.png")
        );
        assert_eq!(parsed.launch.as_deref(), Some("action=open"));

        // Legacy ToastText02 template
        let legacy = r#"<toast><visual><binding template="ToastText02"><text id="1">Battery Low</text><text id="2">15% remaining</text></binding></visual></toast>"#;
        let parsed_legacy = parse_toast_xml(legacy).expect("legacy ToastText02 must parse");
        assert_eq!(parsed_legacy.title, "Battery Low");
        assert_eq!(parsed_legacy.body, "15% remaining");
    }

    #[test]
    fn toast_xml_enforces_size_and_nesting_depth_caps() {
        // 1. Oversized XML (> 128 KiB) must be rejected without allocating huge structures.
        let huge_body = "A".repeat(MAX_TOAST_XML_BYTES + 256);
        let huge_xml =
            format!("<toast><visual><binding><text>{huge_body}</text></binding></visual></toast>");
        assert!(parse_toast_xml(&huge_xml).is_none());
        assert!(decode_xml_bytes(huge_xml.as_bytes()).is_none());

        // 2. Deeply nested XML (> MAX_XML_NESTING_DEPTH) must be rejected cleanly.
        let mut deep = String::new();
        for _ in 0..(MAX_XML_NESTING_DEPTH + 4) {
            deep.push_str("<g>");
        }
        deep.push_str("<text>hi</text>");
        for _ in 0..(MAX_XML_NESTING_DEPTH + 4) {
            deep.push_str("</g>");
        }
        assert!(parse_toast_xml(&deep).is_none());
    }

    #[test]
    fn wal_reader_stops_cleanly_at_corrupted_frame_checksum_without_panic() {
        // Build a minimal valid SQLite DB with empty Notification table on page 2, then append a
        // WAL with one valid committed frame followed by a deliberately corrupted second frame.
        let ps = 4096usize;
        let mut db = vec![0u8; ps * 2];
        db[0..16].copy_from_slice(b"SQLite format 3\0");
        db[16..18].copy_from_slice(&(ps as u16).to_be_bytes());
        db[18] = 2;
        db[19] = 2;
        db[20] = 0;
        db[21] = 64;
        db[22] = 32;
        db[23] = 32;
        db[56..60].copy_from_slice(&1u32.to_be_bytes());

        // Populate sqlite_master leaf on page 1 pointing Notification table to page 2.
        let ddl = "CREATE TABLE Notification (Id INTEGER PRIMARY KEY, HandlerId INTEGER, Type TEXT, Payload BLOB, ArrivalTime INTEGER)";
        let master_rec = encode_record(&[
            SqliteVal::Text("table".into()),
            SqliteVal::Text("Notification".into()),
            SqliteVal::Text("Notification".into()),
            SqliteVal::Int(2),
            SqliteVal::Text(ddl.into()),
        ]);
        let mut cell = Vec::new();
        encode_varint(master_rec.len() as u64, &mut cell);
        encode_varint(1, &mut cell);
        cell.extend_from_slice(&master_rec);
        let cell_off = ps - cell.len();
        db[cell_off..ps].copy_from_slice(&cell);
        db[100] = 0x0D;
        db[103..105].copy_from_slice(&1u16.to_be_bytes());
        db[105..107].copy_from_slice(&(cell_off as u16).to_be_bytes());
        db[108..110].copy_from_slice(&(cell_off as u16).to_be_bytes());

        // Empty leaf page 2 in base DB.
        db[ps] = 0x0D;

        // WAL header (little-endian checksum magic).
        let salt = [0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC, 0xDE, 0xF0];
        let mut wal = vec![0u8; 32];
        wal[0..4].copy_from_slice(&0x377F_0682u32.to_be_bytes());
        wal[4..8].copy_from_slice(&3_007_000u32.to_be_bytes());
        wal[8..12].copy_from_slice(&(ps as u32).to_be_bytes());
        wal[16..24].copy_from_slice(&salt);
        let hdr_ck = wal_checksum(&wal[0..24], (0, 0), false);
        wal[24..28].copy_from_slice(&hdr_ck.0.to_be_bytes());
        wal[28..32].copy_from_slice(&hdr_ck.1.to_be_bytes());

        // Frame 1: valid committed Notification row id=42 on page 2.
        let mut page2_good = vec![0u8; ps];
        page2_good[0] = 0x0D;
        let rec1 = encode_record(&[
            SqliteVal::Null,
            SqliteVal::Int(0),
            SqliteVal::Text("toast".into()),
            SqliteVal::Text(
                "<toast><visual><binding><text>ValidFrame</text></binding></visual></toast>".into(),
            ),
            SqliteVal::Int(100),
        ]);
        let mut c1 = Vec::new();
        encode_varint(rec1.len() as u64, &mut c1);
        encode_varint(42, &mut c1);
        c1.extend_from_slice(&rec1);
        let c1_off = ps - c1.len();
        page2_good[c1_off..ps].copy_from_slice(&c1);
        page2_good[3..5].copy_from_slice(&1u16.to_be_bytes());
        page2_good[5..7].copy_from_slice(&(c1_off as u16).to_be_bytes());
        page2_good[8..10].copy_from_slice(&(c1_off as u16).to_be_bytes());

        let mut f1 = vec![0u8; 24 + ps];
        f1[0..4].copy_from_slice(&2u32.to_be_bytes());
        f1[4..8].copy_from_slice(&2u32.to_be_bytes()); // commit
        f1[8..16].copy_from_slice(&salt);
        f1[24..].copy_from_slice(&page2_good);
        let ck1 = wal_checksum(&f1[24..], wal_checksum(&f1[0..8], hdr_ck, false), false);
        f1[16..20].copy_from_slice(&ck1.0.to_be_bytes());
        f1[20..24].copy_from_slice(&ck1.1.to_be_bytes());
        wal.extend_from_slice(&f1);

        // Frame 2: deliberately corrupted checksum trying to overwrite page 2 with garbage.
        let mut f2 = vec![0xFFu8; 24 + ps];
        f2[0..4].copy_from_slice(&2u32.to_be_bytes());
        f2[4..8].copy_from_slice(&2u32.to_be_bytes());
        f2[8..16].copy_from_slice(&salt);
        f2[16..20].copy_from_slice(&0xDEAD_BEEFu32.to_be_bytes());
        f2[20..24].copy_from_slice(&0xBAD0_CAFEu32.to_be_bytes());
        wal.extend_from_slice(&f2);

        let rows =
            parse_wpn_sqlite_bytes(&db, &wal, &[]).expect("corrupted tail frame must stop cleanly");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, 42);
        assert!(rows[0].payload_xml.contains("ValidFrame"));
    }

    #[test]
    fn attribution_with_multibyte_text_at_prefix_boundary_does_not_panic() {
        // "from " / "https://" end in the middle of a Cyrillic letter or emoji here.
        for text in [
            "Яндекс Почта",
            "кто.рф",
            "\u{1F4E7}\u{1F4E7} mail",
            "abc\u{1F600}def.com",
        ] {
            assert_eq!(extract_site_domain_from_attribution(text), None, "{text}");
        }
        assert_eq!(
            extract_site_domain_from_attribution("от mail.google.com").as_deref(),
            Some("mail.google.com")
        );
        assert_eq!(
            extract_site_domain_from_attribution("From https://github.com/a").as_deref(),
            Some("github.com")
        );
    }
}
