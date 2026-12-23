//! ISO images: reads ISO 9660 (with Rock Ridge names) and UDF, the format of
//! Microsoft's discs, and writes small ISO 9660 ones. Only what the VM
//! manager needs (what an installation disc holds, its kernel, the answer
//! disc), so nothing has to be mounted and no xorriso/7z is a dependency.

use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::FileExt;
use std::path::PathBuf;

const SEC: u64 = 2048;

fn bad(m: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, m)
}
fn u16le(b: &[u8], o: usize) -> u64 {
    b.get(o..o + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]) as u64)
}
fn u32le(b: &[u8], o: usize) -> u64 {
    b.get(o..o + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as u64)
}
fn u64le(b: &[u8], o: usize) -> u64 {
    u32le(b, o) | u32le(b, o + 4) << 32
}

/// A file or folder of the image: where its bytes are.
#[derive(Clone, Default)]
pub struct Node {
    pub name: String,
    pub dir: bool,
    pub size: u64,
    /// (offset in the image, length)
    ext: Vec<(u64, u64)>,
}

pub struct Iso {
    f: File,
    pub label: String,
    iso: Option<Node>,
    udf: Option<(Node, u64)>, // root, byte offset of the partition
}

// Folders are read whole: a broken image must not ask for gigabytes.
const MAX_DIR: u64 = 16 << 20;

impl Iso {
    pub fn open(path: &str) -> io::Result<Iso> {
        let mut me = Iso { f: File::open(path)?, label: String::new(), iso: None, udf: None };
        if let Ok(b) = me.raw(16 * SEC, SEC) {
            if b[0] == 1 && &b[1..6] == b"CD001" {
                me.label = String::from_utf8_lossy(&b[40..72]).trim().to_string();
                let r = &b[156..190];
                me.iso = Some(Node { name: String::new(), dir: true, size: u32le(r, 10), ext: vec![(u32le(r, 2) * SEC, u32le(r, 10))] });
            }
        }
        me.udf = me.udf_root();
        if me.iso.is_none() && me.udf.is_none() {
            return Err(bad("not an ISO image"));
        }
        Ok(me)
    }

    fn raw(&self, off: u64, len: u64) -> io::Result<Vec<u8>> {
        let mut b = vec![0; len as usize];
        self.f.read_exact_at(&mut b, off)?;
        Ok(b)
    }

    /// Part of a file. Short only at its end.
    pub fn read(&self, n: &Node, mut off: u64, len: u64) -> io::Result<Vec<u8>> {
        let mut left = len.min(n.size.saturating_sub(off));
        let mut out = Vec::with_capacity(left as usize);
        for &(at, l) in &n.ext {
            if left == 0 {
                break;
            }
            if off >= l {
                off -= l;
                continue;
            }
            let k = left.min(l - off);
            out.extend(self.raw(at + off, k)?);
            left -= k;
            off = 0;
        }
        Ok(out)
    }

    pub fn read_all(&self, n: &Node) -> io::Result<Vec<u8>> {
        if n.size > 1 << 30 {
            return Err(bad("file too big"));
        }
        self.read(n, 0, n.size)
    }

    pub fn copy_to(&self, n: &Node, w: &mut dyn Write) -> io::Result<()> {
        let mut off = 0;
        while off < n.size {
            let b = self.read(n, off, 1 << 20)?;
            if b.is_empty() {
                return Err(bad("the image is cut short"));
            }
            w.write_all(&b)?;
            off += b.len() as u64;
        }
        Ok(())
    }

    /// Microsoft's discs carry only a README in the ISO 9660 half: UDF first.
    pub fn find(&self, path: &str) -> Option<Node> {
        let walk = |root: &Node| {
            let mut cur = root.clone();
            for part in path.split('/').filter(|p| !p.is_empty()) {
                cur = self.list(&cur).ok()?.into_iter().find(|n| n.name.eq_ignore_ascii_case(part))?;
            }
            Some(cur)
        };
        self.udf.as_ref().and_then(|(r, _)| walk(r)).or_else(|| self.iso.as_ref().and_then(walk))
    }

    pub fn text(&self, path: &str) -> Option<String> {
        let n = self.find(path).filter(|n| !n.dir && n.size < 4 << 20)?;
        self.read_all(&n).ok().map(|b| String::from_utf8_lossy(&b).into_owned())
    }

    pub fn list(&self, d: &Node) -> io::Result<Vec<Node>> {
        if !d.dir || d.size > MAX_DIR {
            return Err(bad("not a folder"));
        }
        // UDF offsets are inside its partition, but nodes hold absolute ones,
        // so only the format of the folder's bytes tells the two apart.
        let b = self.read(d, 0, d.size)?;
        if let Some((_, part)) = self.udf {
            if u16le(&b, 0) == 257 {
                return Ok(self.udf_dir(&b, part));
            }
        }
        Ok(iso_dir(&b))
    }

    // ---- UDF ----

    fn udf_root(&self) -> Option<(Node, u64)> {
        let a = self.raw(256 * SEC, SEC).ok()?;
        if u16le(&a, 0) != 2 {
            return None;
        }
        let (len, loc) = (u32le(&a, 16), u32le(&a, 20));
        let (mut part, mut fsd) = (None, None);
        for i in 0..(len / SEC).min(64) {
            let d = self.raw((loc + i) * SEC, SEC).ok()?;
            match u16le(&d, 0) {
                5 => part = Some(u32le(&d, 188) * SEC),
                6 => fsd = Some(u32le(&d, 252)),
                8 => break,
                _ => {}
            }
        }
        let part = part?;
        let f = self.raw(part + fsd? * SEC, SEC).ok()?;
        if u16le(&f, 0) != 256 {
            return None;
        }
        Some((self.udf_node(String::new(), u32le(&f, 404), part)?, part))
    }

    fn udf_node(&self, name: String, block: u64, part: u64) -> Option<Node> {
        let at = part + block * SEC;
        let b = self.raw(at, SEC).ok()?;
        let (ea, ad) = match u16le(&b, 0) {
            261 => (168, 176),
            266 => (208, 216),
            _ => return None,
        };
        let start = ad + u32le(&b, ea) as usize;
        let adlen = u32le(&b, ea + 4) as usize;
        let size = u64le(&b, 56);
        let mut n = Node { name, dir: b[27] == 4, size, ext: vec![] };
        let kind = u16le(&b, 34) & 7;
        if kind == 3 {
            n.ext.push((at + start as u64, size));
            return Some(n);
        }
        let step = if kind == 0 { 8 } else { 16 };
        let mut o = start;
        while o + step <= (start + adlen).min(b.len()) {
            let l = u32le(&b, o) & 0x3fff_ffff;
            if l == 0 {
                break;
            }
            n.ext.push((part + u32le(&b, o + 4) * SEC, l));
            o += step;
        }
        Some(n)
    }

    fn udf_dir(&self, b: &[u8], part: u64) -> Vec<Node> {
        let mut out = vec![];
        let mut o = 0;
        while o + 38 <= b.len() && u16le(b, o) == 257 {
            let (chars, l) = (b[o + 18], b[o + 19] as usize);
            let iu = u16le(b, o + 36) as usize;
            let s = o + 38 + iu;
            // parent (8) and deleted (4) entries are not files
            if chars & 0x0c == 0 && l > 1 && s + l <= b.len() {
                let raw = &b[s + 1..s + l];
                let name = if b[s] == 16 {
                    String::from_utf16_lossy(&raw.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>())
                } else {
                    raw.iter().map(|&c| c as char).collect()
                };
                out.extend(self.udf_node(name, u32le(b, o + 24), part));
            }
            o += (38 + iu + l + 3) & !3;
        }
        out
    }
}

fn iso_dir(b: &[u8]) -> Vec<Node> {
    let mut out: Vec<Node> = vec![];
    let (mut o, mut more) = (0usize, false);
    while o < b.len() {
        let len = b[o] as usize;
        if len < 34 || o + len > b.len() {
            // records do not cross sectors: go to the next one
            o = (o / SEC as usize + 1) * SEC as usize;
            continue;
        }
        let r = &b[o..o + len];
        o += len;
        let nl = r[32] as usize;
        if 33 + nl > len || (nl == 1 && r[33] < 2) {
            continue; // "." and ".."
        }
        let mut name = String::from_utf8_lossy(&r[33..33 + nl]).into_owned();
        if let Some(i) = name.find(';') {
            name.truncate(i);
        }
        let name = name.trim_end_matches('.').to_string();
        let ext = (u32le(r, 2) * SEC, u32le(r, 10));
        if more {
            if let Some(n) = out.last_mut() {
                n.ext.push(ext);
                n.size += ext.1;
            }
        } else {
            // Rock Ridge: the real name, in NM entries
            let (mut s, mut rr) = (33 + nl + (1 - nl % 2), String::new());
            while s + 4 <= len && r[s + 2] >= 4 && s + r[s + 2] as usize <= len {
                let l = r[s + 2] as usize;
                if &r[s..s + 2] == b"NM" && l > 5 {
                    rr.push_str(&String::from_utf8_lossy(&r[s + 5..s + l]));
                }
                s += l;
            }
            out.push(Node { name: if rr.is_empty() { name } else { rr }, dir: r[25] & 2 != 0, size: ext.1, ext: vec![ext] });
        }
        more = r[25] & 0x80 != 0; // a file over 4 GiB goes on in the next record
    }
    out
}

// ---- writing ---------------------------------------------------------------

pub enum Data {
    Bytes(Vec<u8>),
    File(PathBuf),
}

impl Data {
    fn len(&self) -> io::Result<u64> {
        Ok(match self {
            Data::Bytes(b) => b.len() as u64,
            Data::File(p) => p.metadata()?.len(),
        })
    }
}

fn both32(v: u64) -> [u8; 8] {
    let (l, b) = ((v as u32).to_le_bytes(), (v as u32).to_be_bytes());
    [l[0], l[1], l[2], l[3], b[0], b[1], b[2], b[3]]
}

fn record(name: &[u8], at: u64, size: u64, dir: bool) -> Vec<u8> {
    let pad = 1 - name.len() % 2;
    let mut r = vec![(33 + name.len() + pad) as u8, 0];
    r.extend(both32(at));
    r.extend(both32(size));
    r.extend([126, 1, 1, 0, 0, 0, 0]); // a fixed date: the same files give the same disc
    r.push(if dir { 2 } else { 0 });
    r.extend([0, 0, 1, 0, 0, 1]);
    r.push(name.len() as u8);
    r.extend(name);
    r.resize(33 + name.len() + pad, 0);
    r
}

/// Writes `files` (path in the disc -> content). Names go in upper case with
/// a version, as ISO 9660 wants; Linux and Windows both show them back right.
pub fn write(out: &mut (impl Write + Seek), label: &str, files: &BTreeMap<String, Data>) -> io::Result<()> {
    let up = |s: &str| s.to_ascii_uppercase();
    // dir path ("" = root) -> children (name, is dir)
    let mut dirs: BTreeMap<String, BTreeMap<String, bool>> = BTreeMap::from([(String::new(), BTreeMap::new())]);
    for p in files.keys() {
        let mut parent = String::new();
        let parts: Vec<&str> = p.split('/').collect();
        for (i, c) in parts.iter().enumerate() {
            let c = up(c);
            if c.is_empty() || c.len() > 30 {
                return Err(bad("name not valid for the disc"));
            }
            let last = i + 1 == parts.len();
            dirs.entry(parent.clone()).or_default().insert(c.clone(), !last);
            parent = if parent.is_empty() { c } else { format!("{parent}/{c}") };
            if !last {
                dirs.entry(parent.clone()).or_default();
            }
        }
    }
    let data: BTreeMap<String, &Data> = files.iter().map(|(k, v)| (up(k), v)).collect();
    // Path tables want parents before children: by depth, then by name.
    let mut order: Vec<String> = dirs.keys().cloned().collect();
    order.sort_by_key(|d| (if d.is_empty() { 0 } else { d.split('/').count() }, d.clone()));

    let ident = |n: &str, dir: bool| if dir { n.as_bytes().to_vec() } else if n.contains('.') { format!("{n};1").into_bytes() } else { format!("{n}.;1").into_bytes() };
    let dir_size = |d: &str| {
        let mut o = 68u64;
        for (n, isdir) in &dirs[d] {
            let l = record(&ident(n, *isdir), 0, 0, *isdir).len() as u64;
            if o % SEC + l > SEC {
                o = o.div_ceil(SEC) * SEC;
            }
            o += l;
        }
        o.div_ceil(SEC) * SEC
    };
    let table_len: u64 = order.iter().map(|d| { let l = d.rsplit('/').next().unwrap_or("").len().max(1) as u64; 8 + l + l % 2 }).sum();
    let tsec = table_len.div_ceil(SEC);
    let mut next = 18 + 2 * tsec;
    let mut at: BTreeMap<String, (u64, u64)> = BTreeMap::new(); // sector, size
    for d in &order {
        let s = dir_size(d);
        at.insert(format!("{d}/"), (next, s));
        next += s / SEC;
    }
    for (p, d) in &data {
        let s = d.len()?;
        if s >= 1 << 32 {
            return Err(bad("file too big for the disc"));
        }
        at.insert(p.clone(), (next, s));
        next += s.div_ceil(SEC).max(1);
    }

    let mut pvd = vec![0u8; SEC as usize];
    pvd[0] = 1;
    pvd[1..7].copy_from_slice(b"CD001\x01");
    let txt = |b: &mut [u8], s: &str| {
        b.fill(b' ');
        let n = s.len().min(b.len());
        b[..n].copy_from_slice(&s.as_bytes()[..n]);
    };
    txt(&mut pvd[8..40], "");
    txt(&mut pvd[40..72], label);
    pvd[80..88].copy_from_slice(&both32(next));
    for o in [120, 124] {
        pvd[o..o + 4].copy_from_slice(&[1, 0, 0, 1]);
    }
    pvd[128..132].copy_from_slice(&[0, 8, 8, 0]);
    pvd[132..140].copy_from_slice(&both32(table_len));
    pvd[140..144].copy_from_slice(&18u32.to_le_bytes());
    pvd[148..152].copy_from_slice(&((18 + tsec) as u32).to_be_bytes());
    let root = at["/"];
    pvd[156..190].copy_from_slice(&record(&[0], root.0, root.1, true));
    // Different contents, different volume: Windows tells discs apart by this
    // sector alone, and would go on showing the files of the one before.
    let mut h = Sha256::new();
    for (p, d) in &data {
        h.update(p.as_bytes());
        match d {
            Data::Bytes(b) => h.update(b),
            Data::File(f) => { io::copy(&mut File::open(f)?, &mut h)?; }
        }
    }
    txt(&mut pvd[190..813], &h.finalize().iter().map(|b| format!("{b:02X}")).collect::<String>());
    for o in [813, 830, 847, 864] {
        pvd[o..o + 16].fill(b'0');
    }
    pvd[881] = 1;

    out.write_all(&vec![0; 16 * SEC as usize])?;
    out.write_all(&pvd)?;
    let mut end = vec![0u8; SEC as usize];
    end[0] = 255;
    end[1..7].copy_from_slice(b"CD001\x01");
    out.write_all(&end)?;
    for big in [false, true] {
        let mut t = vec![];
        for d in &order {
            let (parent, name) = d.rsplit_once('/').unwrap_or(("", d));
            let pn = order.iter().position(|x| x == parent).unwrap_or(0) as u16 + 1;
            let name: &[u8] = if d.is_empty() { &[0] } else { name.as_bytes() };
            let sec = at[&format!("{d}/")].0 as u32;
            t.extend([name.len() as u8, 0]);
            t.extend(if big { sec.to_be_bytes() } else { sec.to_le_bytes() });
            t.extend(if big { pn.to_be_bytes() } else { pn.to_le_bytes() });
            t.extend(name);
            t.resize(t.len() + name.len() % 2, 0);
        }
        t.resize((tsec * SEC) as usize, 0);
        out.write_all(&t)?;
    }
    for d in &order {
        let me = at[&format!("{d}/")];
        let up = at[&format!("{}/", d.rsplit_once('/').map_or("", |x| x.0))];
        let mut b = record(&[0], me.0, me.1, true);
        b.extend(record(&[1], up.0, up.1, true));
        for (n, isdir) in &dirs[d] {
            let full = if d.is_empty() { n.clone() } else { format!("{d}/{n}") };
            let (s, l) = at[&if *isdir { format!("{full}/") } else { full }];
            let r = record(&ident(n, *isdir), s, l, *isdir);
            if b.len() % SEC as usize + r.len() > SEC as usize {
                b.resize(b.len().div_ceil(SEC as usize) * SEC as usize, 0);
            }
            b.extend(r);
        }
        b.resize(me.1 as usize, 0);
        out.write_all(&b)?;
    }
    for (p, d) in &data {
        out.seek(SeekFrom::Start(at[p].0 * SEC))?;
        match d {
            Data::Bytes(b) => out.write_all(b)?,
            Data::File(f) => {
                if io::copy(&mut File::open(f)?.take(at[p].1), out)? != at[p].1 {
                    return Err(bad("the file changed while it was being copied"));
                }
            }
        }
    }
    // whole sectors, plus the 150 of padding drives expect to read ahead
    out.seek(SeekFrom::Start((next + 150) * SEC - 1))?;
    out.write_all(&[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_read_back() {
        let dir = std::env::temp_dir().join(format!("vexyon-iso-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("t.iso");
        let mut files = BTreeMap::new();
        files.insert("user-data".to_string(), Data::Bytes(b"hello".to_vec()));
        files.insert("empty".to_string(), Data::Bytes(vec![]));
        files.insert("$WinPEDriver$/viostor/viostor.inf".to_string(), Data::Bytes(vec![7; 5000]));
        for i in 0..90 {
            files.insert(format!("many/file-number-{i:03}.txt"), Data::Bytes(format!("{i}").into_bytes()));
        }
        write(&mut File::create(&p).unwrap(), "CIDATA", &files).unwrap();
        let iso = Iso::open(p.to_str().unwrap()).unwrap();
        assert_eq!(iso.label, "CIDATA");
        assert_eq!(iso.text("user-data").unwrap(), "hello");
        assert_eq!(iso.text("empty").unwrap(), "");
        assert_eq!(iso.read_all(&iso.find("$winpedriver$/VIOSTOR/viostor.inf").unwrap()).unwrap(), vec![7; 5000]);
        assert_eq!(iso.list(&iso.find("many").unwrap()).unwrap().len(), 90);
        assert_eq!(iso.text("many/file-number-089.txt").unwrap(), "89");
        assert!(iso.find("nothing").is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
