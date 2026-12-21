//! Bounded POSIX-like virtual filesystem; never opens a host path.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

const LIMIT: usize = 1024 * 1024;
const ENTRIES: usize = 512;
const LINKS: usize = 16;
const PATH: usize = 512;
const HOME: &str = "/home/user";
const CODES: &[&str] = &[
    "pwd", "cd", "ls", "mkdir", "rmdir", "touch", "cat", "cp", "mv", "rm", "stat", "chmod",
    "chown", "head", "tail", "find", "ln", "umask", "id",
];

type R<T> = Result<T, String>;
fn err<T>(code: &str) -> R<T> {
    Err(code.into())
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Entry {
    uid: u32,
    gid: u32,
    mode: u16,
    data: Data,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
enum Data {
    Directory,
    File(Vec<u8>),
    Link(String),
}
#[derive(Clone, Debug)]
pub struct Vfs {
    entries: BTreeMap<String, Entry>,
    cwd: String,
    mask: u16,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    version: u8,
    cwd: String,
    mask: u16,
    records: Vec<(String, Entry)>,
}

fn parent(p: &str) -> &str {
    p.rsplit_once('/')
        .map_or("/", |(d, _)| if d.is_empty() { "/" } else { d })
}
fn base(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or("")
}
fn beneath(path: &str, root: &str) -> bool {
    path == root
        || if root == "/" {
            path.starts_with('/')
        } else {
            path.strip_prefix(root)
                .is_some_and(|tail| tail.starts_with('/'))
        }
}
fn join(dir: &str, child: &str) -> String {
    if dir == "/" {
        format!("/{child}")
    } else {
        format!("{dir}/{child}")
    }
}
fn valid_component(s: &str) -> bool {
    let stem = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    if s.is_empty()
        || s.len() > 128
        || s.ends_with('.')
        || s.ends_with(' ')
        || s.chars()
            .any(|c| c.is_control() || matches!(c, '\\' | ':' | '<' | '>' | '"' | '|' | '*' | '?'))
        || matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CLOCK$")
    {
        return false;
    }
    !["COM", "LPT"].iter().any(|prefix| {
        stem.strip_prefix(prefix).is_some_and(|n| {
            matches!(
                n,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    })
}
fn normalize(p: &str, cwd: &str) -> R<String> {
    if p.is_empty() || p.len() > PATH || p.starts_with("//") {
        return err("EINVAL_PATH");
    }
    let mut path = if p.starts_with('/') {
        "/".to_owned()
    } else {
        cwd.to_owned()
    };
    for s in p.split('/') {
        if s.is_empty() || s == "." {
            continue;
        }
        if s == ".." || !valid_component(s) {
            return err("EINVAL_PATH");
        }
        path = join(&path, s);
        if path.len() > PATH {
            return err("ENAMETOOLONG");
        }
    }
    Ok(path)
}
fn mode_number(s: &str) -> R<u16> {
    if s.is_empty() || s.len() > 4 || !s.bytes().all(|c| (b'0'..=b'7').contains(&c)) {
        return err("EINVAL_MODE");
    }
    let mode = u16::from_str_radix(s, 8).map_err(|_| "EINVAL_MODE".to_owned())?;
    if mode > 0o777 {
        return err("EINVAL_MODE");
    }
    Ok(mode)
}

impl Default for Vfs {
    fn default() -> Self {
        Self::new()
    }
}
impl Vfs {
    pub fn new() -> Self {
        let mut entries = BTreeMap::new();
        for (p, uid, mode) in [
            ("/", 0, 0o755),
            ("/home", 0, 0o755),
            (HOME, 1000, 0o755),
            ("/tmp", 1000, 0o755),
        ] {
            entries.insert(
                p.to_owned(),
                Entry {
                    uid,
                    gid: uid,
                    mode,
                    data: Data::Directory,
                },
            );
        }
        Self {
            entries,
            cwd: HOME.into(),
            mask: 0o022,
        }
    }
    pub fn cwd(&self) -> &str {
        &self.cwd
    }
    pub fn paths(&self) -> Vec<String> {
        self.entries
            .keys()
            .filter(|p| {
                if self.resolve(p, false).is_err() {
                    return false;
                }
                let mut d = parent(p);
                loop {
                    if self.directory(d, 5).is_err() {
                        return false;
                    }
                    if d == "/" {
                        return true;
                    }
                    d = parent(d)
                }
            })
            .cloned()
            .collect()
    }
    fn entry(&self, p: &str) -> R<&Entry> {
        self.entries.get(p).ok_or_else(|| "ENOENT".into())
    }
    fn permitted(&self, entry: &Entry, bits: u16) -> R<()> {
        // The public simulator session is immutable uid=gid=1000.
        let shift = if entry.uid == 1000 {
            6
        } else if entry.gid == 1000 {
            3
        } else {
            0
        };
        if (entry.mode >> shift) & bits == bits {
            Ok(())
        } else {
            err("EACCES")
        }
    }
    fn directory(&self, p: &str, bits: u16) -> R<()> {
        let n = self.entry(p)?;
        if n.data != Data::Directory {
            return err("ENOTDIR");
        }
        self.permitted(n, bits)
    }
    fn resolve(&self, p: &str, final_link: bool) -> R<String> {
        let mut logical = normalize(p, &self.cwd)?;
        for _ in 0..=LINKS {
            let parts: Vec<&str> = logical.split('/').filter(|q| !q.is_empty()).collect();
            let mut here = "/".to_owned();
            let mut redirect = None;
            for (i, name) in parts.iter().enumerate() {
                self.directory(&here, 1)?;
                let at = join(&here, name);
                let n = self.entry(&at)?;
                if let Data::Link(to) = &n.data {
                    if final_link || i + 1 < parts.len() {
                        let dest = normalize(to, &here)?;
                        let joined = if i + 1 == parts.len() {
                            dest
                        } else {
                            join(&dest, &parts[i + 1..].join("/"))
                        };
                        if joined.len() > PATH {
                            return err("ENAMETOOLONG");
                        }
                        redirect = Some(joined);
                        break;
                    }
                }
                here = at;
            }
            if let Some(next) = redirect {
                logical = next;
            } else {
                if p.len() > 1 && p.ends_with('/') {
                    self.directory(&here, 1)?;
                }
                return Ok(here);
            }
        }
        err("ELOOP")
    }
    fn destination(&self, p: &str) -> R<String> {
        let n = normalize(p, &self.cwd)?;
        if n == "/" {
            return err("EPERM_ROOT");
        }
        let up = self.resolve(parent(&n), true)?;
        self.directory(&up, 3)?;
        let dest = join(&up, base(&n));
        if dest.len() > PATH {
            return err("ENAMETOOLONG");
        }
        Ok(dest)
    }
    fn created(&self, data: Data, mode: u16) -> Entry {
        Entry {
            uid: 1000,
            gid: 1000,
            mode: mode & !self.mask,
            data,
        }
    }
    fn limits(&self) -> R<()> {
        let mut size = 0usize;
        if self.entries.len() > ENTRIES {
            return err("EDQUOT_ENTRIES");
        }
        for n in self.entries.values() {
            size += match &n.data {
                Data::File(x) => x.len(),
                Data::Link(x) => x.len(),
                Data::Directory => 0,
            };
            if size > LIMIT {
                return err("EDQUOT_BYTES");
            }
        }
        Ok(())
    }
    pub fn read_file(&self, p: &str) -> R<Vec<u8>> {
        let r = self.resolve(p, true)?;
        let n = self.entry(&r)?;
        self.permitted(n, 4)?;
        match &n.data {
            Data::File(bytes) => Ok(bytes.clone()),
            _ => err("EISDIR"),
        }
    }
    pub fn write_file(&mut self, p: &str, bytes: &[u8], append: bool) -> R<()> {
        let mut working = self.clone();
        working.set_file(p, bytes, append)?;
        working.limits()?;
        *self = working;
        Ok(())
    }
    fn set_file(&mut self, p: &str, bytes: &[u8], append: bool) -> R<()> {
        if bytes.len() > LIMIT {
            return err("EDQUOT_BYTES");
        }
        match self.resolve(p, true) {
            Ok(actual) => {
                let n = self.entry(&actual)?;
                self.permitted(n, 2)?;
                let n = self.entries.get_mut(&actual).ok_or("ENOENT")?;
                if let Data::File(x) = &mut n.data {
                    if append && x.len() + bytes.len() > LIMIT {
                        return err("EDQUOT_BYTES");
                    }
                    if !append {
                        x.clear()
                    }
                    x.extend_from_slice(bytes);
                    return Ok(());
                }
                return err("EISDIR");
            }
            Err(e) if e == "ENOENT" => {}
            Err(e) => return Err(e),
        }
        if p.ends_with('/') {
            return err("ENOTDIR");
        }
        let d = self.destination(p)?;
        if self.entries.contains_key(&d) {
            return err("EEXIST");
        }
        self.entries
            .insert(d, self.created(Data::File(bytes.to_vec()), 0o666));
        Ok(())
    }
    pub fn to_bytes(&self) -> R<Vec<u8>> {
        self.limits()?;
        let body = serde_json::to_vec(&Snapshot {
            version: 1,
            cwd: self.cwd.clone(),
            mask: self.mask,
            records: self
                .entries
                .iter()
                .map(|(p, e)| (p.clone(), e.clone()))
                .collect(),
        })
        .map_err(|_| "SNAPSHOT_ENCODING".to_owned())?;
        let mut out = snapshot_header(&body);
        out.extend_from_slice(&body);
        Ok(out)
    }
    pub fn from_bytes(bytes: &[u8]) -> R<Self> {
        if bytes.len() > 5 * LIMIT {
            return err("SNAPSHOT_SIZE");
        }
        let split = bytes
            .iter()
            .take(128)
            .position(|b| *b == b'\n')
            .ok_or("SNAPSHOT_HEADER")?;
        let body = &bytes[split + 1..];
        if bytes[..=split] != snapshot_header(body) {
            return err("SNAPSHOT_CHECKSUM");
        }
        let s: Snapshot =
            serde_json::from_slice(body).map_err(|_| "SNAPSHOT_INVALID".to_owned())?;
        if s.version != 1 || s.mask > 0o777 || s.records.len() > ENTRIES {
            return err("SNAPSHOT_VERSION_OR_BOUNDS");
        }
        let mut entries = BTreeMap::new();
        let mut last = String::new();
        for (p, e) in s.records {
            if normalize(&p, "/")? != p
                || p <= last
                || e.mode > 0o777
                || ![0, 1000].contains(&e.uid)
                || ![0, 1000].contains(&e.gid)
            {
                return err("SNAPSHOT_RECORD");
            }
            if let Data::Link(x) = &e.data {
                normalize(x, parent(&p))?;
            }
            last = p.clone();
            entries.insert(p, e);
        }
        let v = Self {
            entries,
            cwd: s.cwd,
            mask: s.mask,
        };
        v.limits()?;
        for (p, n) in &v.entries {
            if p != "/" && v.entry(parent(p))?.data != Data::Directory {
                return err("SNAPSHOT_ORPHAN");
            }
            if n.uid == 0 && !["/", "/home"].contains(&p.as_str()) {
                return err("SNAPSHOT_OWNER");
            }
        }
        let expected = Self::new();
        for p in ["/", "/home"] {
            if v.entry(p)? != expected.entry(p)? {
                return err("SNAPSHOT_ROOT");
            }
        }
        for p in [HOME, "/tmp"] {
            let n = v.entry(p)?;
            if n.data != Data::Directory || n.uid != 1000 || n.gid != 1000 {
                return err("SNAPSHOT_ROOT");
            }
        }
        if normalize(&v.cwd, "/")? != v.cwd || v.entry(&v.cwd)?.data != Data::Directory {
            return err("SNAPSHOT_CWD");
        }
        Ok(v)
    }
    pub fn run(&mut self, argv: &[String], stdin: &[u8]) -> Option<R<Vec<u8>>> {
        let name = argv.first()?.as_str();
        if !CODES.contains(&name) {
            return None;
        }
        Some((|| {
            if argv.len() > 128 || stdin.len() > LIMIT || argv.iter().any(|a| a.len() > PATH) {
                return err("E2BIG");
            }
            let mut working = self.clone();
            let output = working.command(name, &argv[1..], stdin)?;
            working.limits()?;
            if output.len() > LIMIT {
                return err("EOUTPUT_LIMIT");
            }
            *self = working;
            Ok(output)
        })())
    }
    fn command(&mut self, name: &str, a: &[String], stdin: &[u8]) -> R<Vec<u8>> {
        let mut out = Vec::new();
        if matches!(
            name,
            "mkdir" | "touch" | "rm" | "rmdir" | "cp" | "mv" | "stat" | "chmod" | "chown" | "cd"
        ) && a.iter().any(|x| x.starts_with('-'))
        {
            return err("EINVAL_USAGE");
        }
        match name {
            "pwd" if a.is_empty() => line(&mut out, &self.cwd),
            "id" if a.is_empty() => line(&mut out, "uid=1000(user) gid=1000(user)"),
            "cd" if a.len() <= 1 => {
                let p = self.resolve(a.first().map_or(HOME, String::as_str), true)?;
                self.directory(&p, 1)?;
                self.cwd = p;
            }
            "umask" if a.len() <= 1 => {
                if let Some(m) = a.first() {
                    self.mask = mode_number(m)?
                } else {
                    line(&mut out, &format!("{:04o}", self.mask))
                }
            }
            "mkdir" | "touch" | "rmdir" | "rm" if !a.is_empty() => {
                for p in a {
                    if name == "touch" && self.resolve(p, true).is_ok() {
                        let n = self.entry(&self.resolve(p, true)?)?;
                        self.permitted(n, 2)?;
                        continue;
                    }
                    let d = self.destination(p)?;
                    match name {
                        "mkdir" | "touch" => {
                            if self.entries.contains_key(&d) {
                                return err("EEXIST");
                            }
                            if name == "touch" && p.ends_with('/') {
                                return err("ENOTDIR");
                            }
                            let entry = if name == "mkdir" {
                                self.created(Data::Directory, 0o777)
                            } else {
                                self.created(Data::File(Vec::new()), 0o666)
                            };
                            self.entries.insert(d, entry);
                        }
                        "rmdir" | "rm" => {
                            if ["/home", HOME, "/tmp"].contains(&d.as_str())
                                || beneath(&self.cwd, &d)
                            {
                                return err("EPERM_PROTECTED");
                            }
                            let folder = self.entry(&d)?.data == Data::Directory;
                            if p.ends_with('/') && !folder {
                                return err("ENOTDIR");
                            }
                            if name == "rmdir" && !folder {
                                return err("ENOTDIR");
                            }
                            if name == "rm" && folder {
                                return err("EISDIR");
                            }
                            if self.entries.keys().any(|k| k != &d && beneath(k, &d)) {
                                return err("ENOTEMPTY");
                            }
                            self.entries.remove(&d);
                        }
                        _ => unreachable!(),
                    }
                }
            }
            "ln" if a.len() == 3 && a[0] == "-s" => {
                let d = self.destination(&a[2])?;
                if a[2].ends_with('/') {
                    return err("ENOTDIR");
                }
                if self.entries.contains_key(&d) {
                    return err("EEXIST");
                }
                normalize(&a[1], parent(&d))?;
                self.entries
                    .insert(d, self.created(Data::Link(a[1].clone()), 0o777));
            }
            "cp" | "mv" if a.len() == 2 => {
                let src = self.resolve(&a[0], name == "cp")?;
                let dest = match self.resolve(&a[1], true) {
                    Ok(p) if self.entry(&p)?.data == Data::Directory => {
                        self.destination(&join(&p, base(&src)))?
                    }
                    _ if a[1].ends_with('/') => return err("ENOTDIR"),
                    _ => self.destination(&a[1])?,
                };
                if self.entries.contains_key(&dest) {
                    return err("EEXIST");
                }
                if name == "cp" {
                    self.set_file(&dest, &self.read_file(&src)?, false)?
                } else {
                    if ["/", "/home", HOME, "/tmp"].contains(&src.as_str())
                        || beneath(&self.cwd, &src)
                    {
                        return err("EPERM_PROTECTED");
                    }
                    self.directory(parent(&src), 3)?;
                    if beneath(&dest, &src) {
                        return err("EINVAL_MOVE");
                    }
                    let moved: Vec<_> = self
                        .entries
                        .keys()
                        .filter(|p| beneath(p, &src))
                        .cloned()
                        .collect();
                    for old in moved {
                        let target = format!("{dest}{}", &old[src.len()..]);
                        if target.len() > PATH || self.entries.contains_key(&target) {
                            return err("EINVAL_MOVE");
                        }
                        let item = self.entries.remove(&old).ok_or("ENOENT")?;
                        self.entries.insert(target, item);
                    }
                }
            }
            "chmod" if a.len() == 2 => {
                let mode = mode_number(&a[0])?;
                let p = self.resolve(&a[1], true)?;
                let n = self.entries.get_mut(&p).ok_or("ENOENT")?;
                if n.uid != 1000 {
                    return err("EPERM");
                }
                n.mode = mode;
            }
            "chown" if a.len() == 2 => {
                let p = self.resolve(&a[1], true)?;
                let n = self.entry(&p)?;
                let (user, group) = a[0]
                    .split_once(':')
                    .map_or((a[0].as_str(), None), |(u, g)| (u, Some(g)));
                if n.uid != 1000
                    || !matches!(user, "1000" | "user")
                    || group.is_some_and(|g| !matches!(g, "1000" | "user"))
                {
                    return err("EPERM_MODELED_PRIVILEGE");
                }
                // An unprivileged owner can retain their own UID/GID only.
            }
            "cat" | "head" | "tail" => {
                let (files, count) = if name != "cat" && a.first().is_some_and(|x| x == "-n") {
                    let n = a
                        .get(1)
                        .ok_or("EINVAL_USAGE")?
                        .parse::<usize>()
                        .map_err(|_| "EINVAL_USAGE")?;
                    if n > 16384 {
                        return err("E2BIG");
                    }
                    (&a[2..], n)
                } else {
                    (a, 10)
                };
                if files.is_empty() {
                    out = trim(stdin, name, count).to_vec();
                }
                for p in files {
                    let data = if p == "-" {
                        stdin.to_vec()
                    } else {
                        self.read_file(p)?
                    };
                    let fragment = trim(&data, name, count);
                    if out.len() + fragment.len() > LIMIT {
                        return err("EOUTPUT_LIMIT");
                    }
                    out.extend_from_slice(fragment);
                }
            }
            "ls" => {
                let (mut all, mut long, mut paths) = (false, false, Vec::new());
                for x in a {
                    if paths.is_empty() && matches!(x.as_str(), "-a" | "-l" | "-al" | "-la") {
                        all |= x.contains('a');
                        long |= x.contains('l');
                    } else if x.starts_with('-') {
                        return err("EINVAL_USAGE");
                    } else {
                        paths.push(x.as_str())
                    }
                }
                if paths.is_empty() {
                    paths.push(".")
                }
                for x in paths {
                    let p = self.resolve(x, false)?;
                    if self.entry(&p)?.data == Data::Directory {
                        self.directory(&p, 5)?;
                        if all {
                            for q in [".", ".."] {
                                if long {
                                    line(
                                        &mut out,
                                        &describe(
                                            self.entry(if q == "." { &p } else { parent(&p) })?,
                                            q,
                                        ),
                                    )
                                } else {
                                    line(&mut out, q)
                                }
                            }
                        }
                        for (k, n) in &self.entries {
                            if k != &p && parent(k) == p && (all || !base(k).starts_with('.')) {
                                if long {
                                    line(&mut out, &describe(n, base(k)))
                                } else {
                                    line(&mut out, base(k))
                                }
                            }
                        }
                    } else if long {
                        line(&mut out, &describe(self.entry(&p)?, x))
                    } else {
                        line(&mut out, x)
                    }
                }
            }
            "stat" if !a.is_empty() => {
                for x in a {
                    let p = self.resolve(x, false)?;
                    line(&mut out, &describe(self.entry(&p)?, &p))
                }
            }
            "find" if a.len() <= 3 => {
                let top = self.resolve(a.first().map_or(".", String::as_str), false)?;
                let filter = match a.len() {
                    0 | 1 => None,
                    3 if a[1] == "-name" && valid_component(&a[2]) => Some(a[2].as_str()),
                    _ => return err("EINVAL_USAGE"),
                };
                for (p, n) in &self.entries {
                    if beneath(p, &top) && self.resolve(p, false).is_ok() {
                        if n.data == Data::Directory {
                            self.directory(p, 5)?;
                        }
                        if filter.is_none() || filter == Some(base(p)) {
                            line(&mut out, p)
                        }
                    }
                }
            }
            _ => return err("EINVAL_USAGE"),
        }
        if out.len() > LIMIT {
            return err("EOUTPUT_LIMIT");
        }
        Ok(out)
    }
}
// A digest is an integrity checksum, not authentication or authority.
fn snapshot_header(body: &[u8]) -> Vec<u8> {
    format!("philinux-vfs-v1 {:x}\n", Sha256::digest(body)).into_bytes()
}
fn line(v: &mut Vec<u8>, text: &str) {
    if v.len() > LIMIT {
        return;
    }
    if v.len() + text.len() + 1 > LIMIT {
        v.resize(LIMIT + 1, 0);
        return;
    }
    v.extend_from_slice(text.as_bytes());
    v.push(b'\n');
}
fn describe(e: &Entry, p: &str) -> String {
    let (letter, size) = match &e.data {
        Data::Directory => ('d', 0),
        Data::File(v) => ('-', v.len()),
        Data::Link(v) => ('l', v.len()),
    };
    let target = match &e.data {
        Data::Link(x) => format!(" -> {x}"),
        _ => String::new(),
    };
    format!(
        "{letter} {:03o} {} {} {size} {p}{target}",
        e.mode, e.uid, e.gid
    )
}
fn trim<'a>(bytes: &'a [u8], cmd: &str, n: usize) -> &'a [u8] {
    if cmd == "cat" {
        return bytes;
    }
    if n == 0 {
        return &bytes[..0];
    }
    if cmd == "head" {
        let end = bytes
            .iter()
            .enumerate()
            .filter(|(_, c)| **c == b'\n')
            .nth(n - 1)
            .map_or(bytes.len(), |(i, _)| i + 1);
        &bytes[..end]
    } else {
        let len = bytes
            .len()
            .saturating_sub(if bytes.last() == Some(&b'\n') { 1 } else { 0 });
        let start = bytes[..len]
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, c)| **c == b'\n')
            .nth(n - 1)
            .map_or(0, |(i, _)| i + 1);
        &bytes[start..]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn call(fs: &mut Vfs, s: &str) -> R<Vec<u8>> {
        fs.run(
            &s.split_ascii_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>(),
            b"",
        )
        .unwrap()
    }
    #[test]
    fn exact_subset_and_round_trip() {
        let mut fs = Vfs::new();
        assert_eq!(call(&mut fs, "pwd").unwrap(), b"/home/user\n");
        call(&mut fs, "mkdir Work").unwrap();
        call(&mut fs, "cd Work").unwrap();
        fs.write_file("Name", b"first\nlast", false).unwrap();
        fs.write_file("name", b"lower\n", false).unwrap();
        fs.write_file("name", b"more\n", true).unwrap();
        call(&mut fs, "touch .hidden").unwrap();
        assert_eq!(call(&mut fs, "ls").unwrap(), b"Name\nname\n");
        assert_eq!(
            call(&mut fs, "ls -a").unwrap(),
            b".\n..\n.hidden\nName\nname\n"
        );
        assert_eq!(call(&mut fs, "head -n 1 Name").unwrap(), b"first\n");
        assert_eq!(call(&mut fs, "tail -n 1 Name").unwrap(), b"last");
        assert_eq!(call(&mut fs, "tail -n 1 name").unwrap(), b"more\n");
        assert_eq!(call(&mut fs, "head -n 0 Name").unwrap(), b"");
        assert_eq!(
            call(&mut fs, "find . -name Name").unwrap(),
            b"/home/user/Work/Name\n"
        );
        let raw = fs.to_bytes().unwrap();
        let mut new = Vfs::from_bytes(&raw).unwrap();
        assert_eq!(new.to_bytes().unwrap(), raw);
        assert_eq!(
            call(&mut new, "cat Name name").unwrap(),
            b"first\nlastlower\nmore\n"
        );
        assert_eq!(new.cwd(), "/home/user/Work");
    }
    #[test]
    fn symlinks_contained_and_loops_refused() {
        let mut fs = Vfs::new();
        call(&mut fs, "mkdir d").unwrap();
        fs.write_file("d/f", b"fixture", false).unwrap();
        call(&mut fs, "ln -s d local").unwrap();
        assert_eq!(fs.read_file("local/f").unwrap(), b"fixture");
        call(&mut fs, "ln -s /tmp virtualtmp").unwrap();
        fs.write_file("virtualtmp/f", b"fixture", false).unwrap();
        assert_eq!(fs.read_file("/tmp/f").unwrap(), b"fixture");
        call(&mut fs, "ln -s b a").unwrap();
        call(&mut fs, "ln -s a b").unwrap();
        assert_eq!(fs.read_file("a").unwrap_err(), "ELOOP");
        assert!(call(&mut fs, "ln -s ../outside no").is_err());
        assert!(call(&mut fs, "ln -s C:/windows no").is_err());
        call(&mut fs, "rm a").unwrap();
        assert_eq!(fs.read_file("b").unwrap_err(), "ENOENT");
        for p in [
            "..",
            "/home/../escape",
            "//server/share",
            "x\\y",
            "x:stream",
            "NUL.txt",
            "LPT¹",
            "z\0",
        ] {
            assert!(fs.write_file(p, b"x", false).is_err(), "{p}");
        }
    }
    #[test]
    fn permissions_and_atomic_failures() {
        let mut fs = Vfs::new();
        assert_eq!(call(&mut fs, "rm /").unwrap_err(), "EPERM_ROOT");
        assert!(call(&mut fs, "mkdir /outside").is_err());
        call(&mut fs, "umask 077").unwrap();
        call(&mut fs, "touch a").unwrap();
        assert_eq!(
            call(&mut fs, "stat a").unwrap(),
            b"- 600 1000 1000 0 /home/user/a\n"
        );
        call(&mut fs, "chmod 000 a").unwrap();
        assert_eq!(fs.read_file("a").unwrap_err(), "EACCES");
        assert_eq!(fs.write_file("a", b"x", false).unwrap_err(), "EACCES");
        assert!(call(&mut fs, "chmod 4755 a").is_err());
        assert_eq!(
            call(&mut fs, "chown 0:0 a").unwrap_err(),
            "EPERM_MODELED_PRIVILEGE"
        );
        call(&mut fs, "chown 1000:1000 a").unwrap();
        let before = fs.to_bytes().unwrap();
        assert_eq!(call(&mut fs, "mkdir b a").unwrap_err(), "EEXIST");
        assert_eq!(fs.to_bytes().unwrap(), before);
        call(&mut fs, "chmod 400 a").unwrap();
        call(&mut fs, "cp a c").unwrap();
        assert_eq!(call(&mut fs, "mv a c").unwrap_err(), "EEXIST");
        call(&mut fs, "mv a d").unwrap();
        assert_eq!(fs.read_file("a").unwrap_err(), "ENOENT");
        assert_eq!(fs.read_file("d").unwrap(), b"");
        call(&mut fs, "mkdir e").unwrap();
        call(&mut fs, "touch e/f").unwrap();
        assert_eq!(call(&mut fs, "rmdir e").unwrap_err(), "ENOTEMPTY");
        call(&mut fs, "chmod 100 e").unwrap();
        assert!(!fs.paths().contains(&"/home/user/e/f".into()));
    }
    #[test]
    fn bounded_output_and_corruption_refusal() {
        let mut fs = Vfs::new();
        fs.write_file("big", &vec![1; LIMIT], false).unwrap();
        let before = fs.to_bytes().unwrap();
        assert_eq!(
            fs.write_file("extra", b"x", false).unwrap_err(),
            "EDQUOT_BYTES"
        );
        assert_eq!(
            fs.write_file("big", b"x", true).unwrap_err(),
            "EDQUOT_BYTES"
        );
        assert_eq!(call(&mut fs, "cat big big").unwrap_err(), "EOUTPUT_LIMIT");
        assert_eq!(fs.to_bytes().unwrap(), before);
        assert!(Vfs::from_bytes(&before).is_ok());
        let mut corrupted = before.clone();
        let len = corrupted.len();
        corrupted[len - 3] ^= 1;
        assert!(Vfs::from_bytes(&corrupted).is_err());
        assert!(Vfs::from_bytes(&before[..before.len() - 1]).is_err());
        assert!(fs.run(&["not-a-command".into()], b"").is_none());
    }
}
