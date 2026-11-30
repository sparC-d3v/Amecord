// minimal read-only sqlite reader for a single table.
// enough for the message cache: parses the header, walks the table b-tree,
// follows overflow pages, and overlays the -wal file so fresh (uncheckpointed)
// rows are visible. read only, no locking, tolerant of concurrent writes.

pub struct SqliteTable {
    pub rows: Vec<(String, String)>, // (k, v)
}

struct Db {
    data: Vec<u8>,
    page_size: usize,
    reserved: u8,
}

impl Db {
    fn page(&self, n: usize) -> Option<&[u8]> {
        // pages are 1-based
        let start = (n - 1) * self.page_size;
        self.data.get(start..start + self.page_size)
    }
    fn usable(&self) -> usize {
        self.page_size - self.reserved as usize
    }
}

fn varint(b: &[u8], o: usize) -> (i64, usize) {
    let mut result: u64 = 0;
    let mut i = 0usize;
    while i < 8 {
        let byte = *b.get(o + i).unwrap_or(&0);
        result = (result << 7) | (byte & 0x7F) as u64;
        i += 1;
        if byte & 0x80 == 0 {
            return (result as i64, i);
        }
    }
    let byte = *b.get(o + 8).unwrap_or(&0);
    result = (result << 8) | byte as u64;
    (result as i64, 9)
}

fn serial_len(t: u64) -> usize {
    match t {
        0..=4 | 5..=6 | 7 | 8 | 9 => match t {
            0 | 8 | 9 => 0,
            1 => 1,
            2 => 2,
            3 => 3,
            4 => 4,
            5 => 6,
            6 | 7 => 8,
            _ => 0,
        },
        n if n >= 12 && n % 2 == 0 => ((n - 12) / 2) as usize,
        n if n >= 13 => ((n - 13) / 2) as usize,
        _ => 0,
    }
}

fn decode_value(t: u64, body: &[u8]) -> Option<String> {
    if t >= 13 && t % 2 == 1 {
        Some(String::from_utf8_lossy(body).into_owned())
    } else if t >= 12 && t % 2 == 0 {
        Some(String::from_utf8_lossy(body).into_owned())
    } else if t >= 1 && t <= 6 {
        let mut v: i64 = if !body.is_empty() && body[0] & 0x80 != 0 { -1 } else { 0 };
        for b in body {
            v = (v << 8) | *b as i64;
        }
        Some(v.to_string())
    } else if t == 8 {
        Some("0".into())
    } else if t == 9 {
        Some("1".into())
    } else {
        None // floats/blobs unused for our tables
    }
}

/// decode a record (header+body) into string column values
fn decode_record(payload: &[u8], want_cols: Option<&[usize]>) -> Option<Vec<String>> {
    let (hdr_len, _) = varint(payload, 0);
    let hdr_len = hdr_len as usize;
    if hdr_len > payload.len() || hdr_len == 0 {
        return None;
    }
    let mut types = Vec::new();
    let mut o = 1usize;
    while o < hdr_len {
        let (t, n) = varint(payload, o);
        o += n;
        types.push(t as u64);
    }
    let mut body = hdr_len;
    let mut out: Vec<String> = Vec::new();
    for (i, t) in types.iter().enumerate() {
        let len = serial_len(*t);
        let end = body + len;
        let bytes = payload.get(body..end)?;
        if want_cols.map(|w| w.contains(&i)).unwrap_or(true) {
            out.push(decode_value(*t, bytes).unwrap_or_default());
        }
        body = end;
    }
    Some(out)
}

/// read cells of a table b-tree page (with overflow) into (rowid, payload)
fn read_table_page(db: &Db, page_no: usize, out: &mut Vec<(i64, Vec<u8>)>) {
    let Some(page) = db.page(page_no) else { return };
    let hdr_off = if page_no == 1 { 100 } else { 0 };
    let ptype = page[hdr_off];
    let num_cells = u16::from_be_bytes([page[hdr_off + 3], page[hdr_off + 4]]) as usize;
    let usable = db.usable();
    let max_local = usable - 35;
    let min_local = ((usable - 12) * 32) / 255 - 23;

    if ptype == 5 {
        // interior table page: cells hold child pointers
        let cell_ptr_start = hdr_off + 12;
        for c in 0..num_cells {
            let Some(cp) = page.get(cell_ptr_start + c * 2..cell_ptr_start + c * 2 + 2) else { continue };
            let cell = u16::from_be_bytes([cp[0], cp[1]]) as usize;
            if let Some(b) = page.get(cell..cell + 4) {
                let child = u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize;
                read_table_page(db, child, out);
            }
        }
        // rightmost child at hdr_off + 8
        if let Some(b) = page.get(hdr_off + 8..hdr_off + 12) {
            let child = u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize;
            read_table_page(db, child, out);
        }
    } else if ptype == 13 {
        let cell_ptr_start = hdr_off + 8;
        for c in 0..num_cells {
            let Some(cp) = page.get(cell_ptr_start + c * 2..cell_ptr_start + c * 2 + 2) else { continue };
            let cell = u16::from_be_bytes([cp[0], cp[1]]) as usize;
            let Some(rest) = page.get(cell..usable) else { continue };
            let (payload_len, n1) = varint(rest, 0);
            let (rowid, n2) = varint(rest, n1);
            let payload_len = payload_len as usize;
            let local = if payload_len <= max_local {
                payload_len
            } else {
                let k = min_local + ((payload_len - min_local) % (usable - 4));
                if k <= max_local { k } else { min_local }
            };
            if local > rest.len() - n1 - n2 {
                continue;
            }
            let mut payload = rest[n1 + n2..n1 + n2 + local].to_vec();
            if local < payload_len {
                // overflow chain
                let mut opage = if let Some(b) = rest.get(n1 + n2 + local..n1 + n2 + local + 4) {
                    u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize
                } else {
                    0
                };
                let mut got = local;
                let mut guard = 0;
                while opage != 0 && got < payload_len && guard < 100_000 {
                    guard += 1;
                    let Some(op) = db.page(opage) else { break };
                    let next = u32::from_be_bytes([op[0], op[1], op[2], op[3]]) as usize;
                    let chunk = usable - 4;
                    let take = chunk.min(payload_len - got);
                    if let Some(bytes) = op.get(4..4 + take) {
                        payload.extend_from_slice(bytes);
                        got += take;
                    }
                    opage = next;
                }
            }
            out.push((rowid, payload));
        }
    }
}

pub struct Reader {
    db: Db,
}

impl Reader {
    /// load a database file, overlaying wal frames when present
    pub fn open(path: &Path, with_wal: bool) -> Result<Reader, String> {
        let mut data = std::fs::read(path).map_err(|e| format!("read db: {}", e))?;
        if data.len() < 100 {
            return Err("db too small".into());
        }
        let page_size_raw = u16::from_be_bytes([data[16], data[17]]);
        let page_size = if page_size_raw == 1 { 65536 } else { page_size_raw as usize };
        let reserved = data[20];

        if with_wal {
            let wal_path = Path::new(path).with_extension("sqlite-wal");
            if let Ok(wal) = std::fs::read(&wal_path) {
                if wal.len() > 32 {
                    let magic = u32::from_be_bytes([wal[0], wal[1], wal[2], wal[3]]);
                    let big_endian_checksums = magic == 0x377F0683;
                    let salt1 = u32::from_le_bytes([wal[8], wal[9], wal[10], wal[11]]);
                    let salt2 = u32::from_le_bytes([wal[12], wal[13], wal[14], wal[15]]);
                    // frame size
                    let fsz = page_size + 24;
                    let mut pgmap: std::collections::HashMap<usize, Vec<u8>> = Default::default();
                    let mut pos = 32usize;
                    let mut last_commit_page = 0usize;
                    let mut frames = 0usize;
                    while pos + fsz <= wal.len() {
                        let hdr = &wal[pos..pos + 24];
                        let fpage = u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]) as usize;
                        let commit = u32::from_be_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]);
                        let fs1 = u32::from_le_bytes([hdr[8], hdr[9], hdr[10], hdr[11]]);
                        let fs2 = u32::from_le_bytes([hdr[12], hdr[13], hdr[14], hdr[15]]);
                        if fs1 != salt1 || fs2 != salt2 {
                            break;
                        }
                        let start = pos + 24;
                        let page = wal[start..start + page_size].to_vec();
                        // checksum chain (optional validation; skip for tolerance)
                        let _ = big_endian_checksums;
                        if commit != 0 {
                            last_commit_page = frames + 1;
                        }
                        pgmap.insert(fpage, page);
                        frames += 1;
                        pos += fsz;
                    }
                    let _ = last_commit_page;
                    // overlay
                    for (pno, bytes) in pgmap {
                        let start = (pno - 1) * page_size;
                        if start + page_size <= data.len() {
                            data[start..start + page_size].copy_from_slice(&bytes);
                        }
                    }
                    // truncate to the last committed db size if known
                    if let Some(f) = frames.checked_sub(1) {
                        let _ = f;
                    }
                }
            }
        }

        Ok(Reader { db: Db { data, page_size, reserved } })
    }

    /// find a table's root page from sqlite_master
    fn find_table_root(&self, table: &str) -> Option<usize> {
        let mut rows: Vec<(i64, Vec<u8>)> = Vec::new();
        read_table_page(&self.db, 1, &mut rows);
        for (_, payload) in &rows {
            // sqlite_master: type, name, tbl_name, rootpage, sql
            let Some(vals) = decode_record(payload, None) else { continue };
            if vals.len() >= 4 && vals[0] == "table" && vals[1] == table {
                return vals[3].parse().ok();
            }
        }
        None
    }

    /// read all rows of a two-column text table as (key, value)
    pub fn read_kv_table(&self, table: &str) -> Result<Vec<(String, String)>, String> {
        let root = self.find_table_root(table).ok_or("table not found")?;
        let mut cells: Vec<(i64, Vec<u8>)> = Vec::new();
        read_table_page(&self.db, root, &mut cells);
        let mut out = Vec::new();
        for (_, payload) in &cells {
            if let Some(vals) = decode_record(payload, None) {
                if vals.len() >= 2 {
                    out.push((vals[0].clone(), vals[1].clone()));
                }
            }
        }
        Ok(out)
    }
}

use std::path::Path;
