//! Isolated application-owned virtual workspace snapshots, never host/guest snapshots.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

type Result<T> = std::result::Result<T, String>;
const MAX_EVENTS: usize = 256;
const MAX_BLOB: usize = 16_384;
const MAX_RECORD: u64 = 90_000;
const QUOTA: usize = 65_536;

fn err(e: impl ToString) -> String {
    e.to_string()
}
fn sha(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
fn ident(s: &str) -> bool {
    (1..=48).contains(&s.len())
        && s.as_bytes()[0].is_ascii_lowercase()
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
fn hash_valid(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Snapshot {
    pub content_sha256: String,
    pub manifest_sha256: String,
    pub bytes: usize,
}
#[derive(Clone, Debug, Serialize)]
pub struct WorkspaceInfo {
    pub workspace: String,
    pub virtual_home: String,
    pub quota_bytes: usize,
    pub referenced_bytes: usize,
    pub snapshot_count: usize,
}
#[derive(Default)]
struct Workspace {
    snapshots: BTreeMap<String, Snapshot>,
    readers: BTreeMap<String, BTreeSet<String>>,
}
#[derive(Default)]
struct State {
    spaces: BTreeMap<(String, String), Workspace>,
    blobs: BTreeMap<String, Vec<u8>>,
    count: usize,
    previous: String,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Create {
        owner: String,
        space: String,
    },
    Save {
        owner: String,
        space: String,
        label: String,
        hash: String,
        bytes: Option<Vec<u8>>,
    },
    Share {
        owner: String,
        space: String,
        label: String,
        reader: String,
    },
    Prune {
        owner: String,
        space: String,
        label: String,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Body {
    schema: u8,
    sequence: usize,
    previous: String,
    action: Action,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    body: Body,
    digest: String,
}

pub struct Store {
    root: PathBuf,
    verify: fn(&[u8]) -> bool,
}

fn regular(path: &Path) -> Result<()> {
    if fs::symlink_metadata(path)
        .map_err(err)?
        .file_type()
        .is_file()
    {
        Ok(())
    } else {
        Err("expected owned regular journal file".into())
    }
}
fn ids(values: &[&str]) -> Result<()> {
    if values.iter().all(|s| ident(s)) {
        Ok(())
    } else {
        Err("invalid logical identifier".into())
    }
}
fn space_ref<'a>(s: &'a State, owner: &str, space: &str) -> Result<&'a Workspace> {
    ids(&[owner, space])?;
    s.spaces
        .get(&(owner.into(), space.into()))
        .ok_or_else(|| "workspace unavailable".into())
}
fn visible<'a>(
    s: &'a State,
    actor: &str,
    owner: &str,
    space: &str,
    label: &str,
) -> Result<&'a Snapshot> {
    ids(&[actor, label])?;
    let w = space_ref(s, owner, space)?;
    if actor != owner && !w.readers.get(label).is_some_and(|r| r.contains(actor)) {
        return Err("snapshot unavailable".into());
    }
    w.snapshots
        .get(label)
        .ok_or_else(|| "snapshot unavailable".into())
}
fn referenced(s: &State, w: &Workspace) -> usize {
    w.snapshots
        .values()
        .map(|x| &x.content_sha256)
        .collect::<BTreeSet<_>>()
        .iter()
        .map(|h| s.blobs[*h].len())
        .sum()
}
fn apply(s: &mut State, a: &Action, verify: fn(&[u8]) -> bool) -> Result<()> {
    match a {
        Action::Create { owner, space } => {
            ids(&[owner, space])?;
            let key = (owner.clone(), space.clone());
            if s.spaces.contains_key(&key) {
                return Err("workspace already exists".into());
            }
            s.spaces.insert(key, Workspace::default());
        }
        Action::Save {
            owner,
            space,
            label,
            hash,
            bytes,
        } => {
            ids(&[label])?;
            if !hash_valid(hash) {
                return Err("invalid content digest".into());
            }
            let w = space_ref(s, owner, space)?;
            if w.snapshots.contains_key(label) {
                return Err("snapshot label in use".into());
            }
            let blob = match bytes {
                Some(b) => {
                    if b.is_empty() || b.len() > MAX_BLOB || sha(b) != *hash || !verify(b) {
                        return Err("invalid snapshot content".into());
                    }
                    if s.blobs.contains_key(hash) {
                        return Err("duplicate payload record".into());
                    }
                    b
                }
                None => s
                    .blobs
                    .get(hash)
                    .ok_or("missing referenced snapshot content")?,
            };
            let extra = if w.snapshots.values().any(|x| x.content_sha256 == *hash) {
                0
            } else {
                blob.len()
            };
            if referenced(s, w) + extra > QUOTA {
                return Err("workspace quota exceeded".into());
            }
            let n = blob.len();
            let canonical =
                serde_json::to_vec(&(1_u8, owner, space, label, hash, n)).map_err(err)?;
            if let Some(b) = bytes {
                s.blobs.insert(hash.clone(), b.clone());
            }
            s.spaces
                .get_mut(&(owner.clone(), space.clone()))
                .unwrap()
                .snapshots
                .insert(
                    label.clone(),
                    Snapshot {
                        content_sha256: hash.clone(),
                        manifest_sha256: sha(&canonical),
                        bytes: n,
                    },
                );
        }
        Action::Share {
            owner,
            space,
            label,
            reader,
        } => {
            ids(&[reader, label])?;
            if reader == owner {
                return Err("owner already has access".into());
            }
            if !space_ref(s, owner, space)?.snapshots.contains_key(label) {
                return Err("snapshot unavailable".into());
            }
            let w = s.spaces.get_mut(&(owner.clone(), space.clone())).unwrap();
            if !w
                .readers
                .entry(label.clone())
                .or_default()
                .insert(reader.clone())
            {
                return Err("duplicate grant".into());
            }
        }
        Action::Prune {
            owner,
            space,
            label,
        } => {
            ids(&[label])?;
            let w = s
                .spaces
                .get_mut(&(owner.clone(), space.clone()))
                .ok_or("workspace unavailable")?;
            let item = w.snapshots.remove(label).ok_or("snapshot unavailable")?;
            w.readers.remove(label);
            if !s.spaces.values().any(|w| {
                w.snapshots
                    .values()
                    .any(|x| x.content_sha256 == item.content_sha256)
            }) {
                s.blobs.remove(&item.content_sha256);
            }
        }
    }
    Ok(())
}

impl Store {
    /// The host must supply a dedicated, trusted root and authenticated actor names.
    /// Shared host users with write access to that root are outside this model.
    pub fn open(root: impl AsRef<Path>, verify: fn(&[u8]) -> bool) -> Result<Self> {
        let root = root.as_ref();
        if !fs::symlink_metadata(root)
            .map_err(err)?
            .file_type()
            .is_dir()
        {
            return Err("workspace root must be a dedicated directory".into());
        }
        let store = Self {
            root: root.canonicalize().map_err(err)?,
            verify,
        };
        store.access(|_| Ok(((), None)))?;
        Ok(store)
    }

    fn access<T>(&self, make: impl FnOnce(&State) -> Result<(T, Option<Action>)>) -> Result<T> {
        let lp = self.root.join("workspace.lock");
        let lock = match OpenOptions::new()
            .write(true)
            .read(true)
            .create_new(true)
            .open(&lp)
        {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                regular(&lp)?;
                OpenOptions::new()
                    .write(true)
                    .read(true)
                    .open(&lp)
                    .map_err(err)?
            }
            Err(e) => return Err(err(e)),
        };
        lock.lock().map_err(err)?;
        let mut seqs = BTreeMap::new();
        for f in fs::read_dir(&self.root).map_err(err)? {
            let f = f.map_err(err)?;
            if let Some(n) = f
                .file_name()
                .to_str()
                .and_then(|n| n.strip_prefix("record-"))
                .and_then(|n| n.strip_suffix(".json"))
                .and_then(|n| n.parse::<usize>().ok())
            {
                if n == 0
                    || n > MAX_EVENTS
                    || f.file_name() != format!("record-{n:04}.json").as_str()
                    || seqs.insert(n, f.path()).is_some()
                {
                    return Err("unexpected journal record name".into());
                }
            }
        }
        let mut state = State {
            previous: "0".repeat(64),
            ..State::default()
        };
        for (n, path) in seqs {
            if n != state.count + 1 {
                return Err("journal gap".into());
            }
            regular(&path)?;
            let mut bytes = Vec::new();
            File::open(path)
                .map_err(err)?
                .take(MAX_RECORD + 1)
                .read_to_end(&mut bytes)
                .map_err(err)?;
            if bytes.len() as u64 > MAX_RECORD {
                return Err("record byte limit".into());
            }
            let r: Record = serde_json::from_slice(&bytes).map_err(err)?;
            if r.body.schema != 1
                || r.body.sequence != n
                || r.body.previous != state.previous
                || sha(&serde_json::to_vec(&r.body).map_err(err)?) != r.digest
            {
                return Err("record schema, order, or digest mismatch".into());
            }
            apply(&mut state, &r.body.action, self.verify)?;
            state.count = n;
            state.previous = r.digest;
        }
        let (out, action) = make(&state)?;
        if let Some(action) = action {
            if state.count >= MAX_EVENTS {
                return Err("journal full".into());
            }
            apply(&mut state, &action, self.verify)?;
            let sequence = state.count + 1;
            let body = Body {
                schema: 1,
                sequence,
                previous: state.previous,
                action,
            };
            let digest = sha(&serde_json::to_vec(&body).map_err(err)?);
            let payload = serde_json::to_vec(&Record { body, digest }).map_err(err)?;
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(err)?
                .as_nanos();
            let temp = self
                .root
                .join(format!(".workspace-pending-{}-{nonce}", std::process::id()));
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp)
                .map_err(err)?;
            file.write_all(&payload)
                .and_then(|_| file.sync_all())
                .map_err(err)?;
            drop(file);
            fs::rename(&temp, self.root.join(format!("record-{sequence:04}.json"))).map_err(err)?;
            #[cfg(unix)]
            File::open(&self.root)
                .and_then(|f| f.sync_all())
                .map_err(err)?;
        }
        Ok(out)
    }

    /// Comparing against an externally preserved witness detects journal suffix rollback.
    pub fn head(&self) -> Result<(usize, String)> {
        self.access(|s| Ok(((s.count, s.previous.clone()), None)))
    }
    pub fn check_head(&self, expected: &(usize, String)) -> Result<()> {
        if &self.head()? == expected {
            Ok(())
        } else {
            Err("journal head witness mismatch".into())
        }
    }

    pub fn create(&self, owner: &str, space: &str) -> Result<()> {
        self.access(|_| {
            Ok((
                (),
                Some(Action::Create {
                    owner: owner.into(),
                    space: space.into(),
                }),
            ))
        })
    }
    pub fn snapshot(&self, actor: &str, space: &str, label: &str, bytes: &[u8]) -> Result<String> {
        if bytes.is_empty() || bytes.len() > MAX_BLOB {
            return Err("snapshot size bound".into());
        }
        let hash = sha(bytes);
        self.access(|s| {
            let data = (!s.blobs.contains_key(&hash)).then(|| bytes.to_vec());
            Ok((
                hash.clone(),
                Some(Action::Save {
                    owner: actor.into(),
                    space: space.into(),
                    label: label.into(),
                    hash: hash.clone(),
                    bytes: data,
                }),
            ))
        })
    }
    pub fn restore(
        &self,
        actor: &str,
        owner: &str,
        space: &str,
        label: &str,
    ) -> Result<(Snapshot, Vec<u8>)> {
        self.access(|s| {
            let item = visible(s, actor, owner, space, label)?;
            let data = s.blobs.get(&item.content_sha256).ok_or("missing content")?;
            Ok(((item.clone(), data.clone()), None))
        })
    }
    pub fn share_read(&self, actor: &str, space: &str, label: &str, reader: &str) -> Result<()> {
        self.access(|_| {
            Ok((
                (),
                Some(Action::Share {
                    owner: actor.into(),
                    space: space.into(),
                    label: label.into(),
                    reader: reader.into(),
                }),
            ))
        })
    }
    pub fn fork(
        &self,
        actor: &str,
        owner: &str,
        space: &str,
        label: &str,
        target_workspace: &str,
        target_label: &str,
    ) -> Result<String> {
        self.access(|s| {
            let hash = visible(s, actor, owner, space, label)?
                .content_sha256
                .clone();
            Ok((
                hash.clone(),
                Some(Action::Save {
                    owner: actor.into(),
                    space: target_workspace.into(),
                    label: target_label.into(),
                    hash,
                    bytes: None,
                }),
            ))
        })
    }
    pub fn diff(
        &self,
        actor: &str,
        owner: &str,
        space: &str,
        a: &str,
        b: &str,
    ) -> Result<(bool, usize)> {
        self.access(|s| {
            let left = &s.blobs[&visible(s, actor, owner, space, a)?.content_sha256];
            let right = &s.blobs[&visible(s, actor, owner, space, b)?.content_sha256];
            let different = left.iter().zip(right).filter(|(x, y)| x != y).count()
                + left.len().abs_diff(right.len());
            Ok(((different != 0, different), None))
        })
    }
    pub fn prune(&self, actor: &str, space: &str, label: &str) -> Result<()> {
        self.access(|_| {
            Ok((
                (),
                Some(Action::Prune {
                    owner: actor.into(),
                    space: space.into(),
                    label: label.into(),
                }),
            ))
        })
    }
    pub fn list(&self, actor: &str) -> Result<Vec<WorkspaceInfo>> {
        ids(&[actor])?;
        self.access(|s| {
            Ok((
                s.spaces
                    .iter()
                    .filter(|((owner, _), _)| owner == actor)
                    .map(|((_, name), w)| WorkspaceInfo {
                        workspace: name.clone(),
                        virtual_home: format!("/home/{actor}/{name}"),
                        quota_bytes: QUOTA,
                        referenced_bytes: referenced(s, w),
                        snapshot_count: w.snapshots.len(),
                    })
                    .collect(),
                None,
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    static N: AtomicUsize = AtomicUsize::new(0);
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let p = std::env::temp_dir().join(format!(
                "kb-r08-fixture-{}-{nonce}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&p).unwrap();
            Self(p)
        }
        fn store(&self) -> Store {
            Store::open(&self.0, |b| b.starts_with(b"vfs:")).unwrap()
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn sharing_fork_diff_and_exact_restore() {
        let f = Fixture::new();
        let s = f.store();
        s.create("alice", "home").unwrap();
        s.create("bob", "home").unwrap();
        let a = s.snapshot("alice", "home", "a", b"vfs:1").unwrap();
        s.snapshot("alice", "home", "b", b"vfs:22").unwrap();
        assert!(s.restore("bob", "alice", "home", "a").is_err());
        assert!(s.fork("bob", "alice", "home", "a", "home", "copy").is_err());
        s.share_read("alice", "home", "a", "bob").unwrap();
        assert_eq!(
            s.diff("alice", "alice", "home", "a", "b").unwrap(),
            (true, 2)
        );
        assert!(s.diff("bob", "alice", "home", "a", "b").is_err());
        assert_eq!(
            s.fork("bob", "alice", "home", "a", "home", "copy").unwrap(),
            a
        );
        s.prune("alice", "home", "a").unwrap();
        assert!(s.restore("bob", "alice", "home", "a").is_err());
        let (label, bytes) = f.store().restore("bob", "bob", "home", "copy").unwrap();
        assert_eq!(label.content_sha256, a);
        assert_eq!(bytes, b"vfs:1");
    }

    #[test]
    fn partial_file_ignored_and_damage_refused() {
        let f = Fixture::new();
        let s = f.store();
        s.create("alice", "home").unwrap();
        s.snapshot("alice", "home", "a", b"vfs:1").unwrap();
        let witness = s.head().unwrap();
        fs::write(f.0.join(".workspace-pending-test"), b"{broken").unwrap();
        assert_eq!(f.store().head().unwrap(), witness);
        fs::remove_file(f.0.join("record-0002.json")).unwrap();
        assert!(f.store().check_head(&witness).is_err());
        fs::write(f.0.join("record-0002.json"), b"{broken").unwrap();
        assert!(Store::open(&f.0, |_| true).is_err());
        assert!(f.0.join(".workspace-pending-test").exists());
    }

    #[test]
    fn concurrent_commit_paths_and_validation() {
        let f = Fixture::new();
        let a = f.store();
        let b = f.store();
        a.create("alice", "home").unwrap();
        let (x, y) = std::thread::scope(|scope| {
            let x = scope.spawn(|| a.snapshot("alice", "home", "one", b"vfs:copy"));
            let y = scope.spawn(|| b.snapshot("alice", "home", "two", b"vfs:copy"));
            (x.join().unwrap().unwrap(), y.join().unwrap().unwrap())
        });
        assert_eq!(x, y);
        let item = a.list("alice").unwrap().remove(0);
        assert_eq!(item.snapshot_count, 2);
        assert_eq!(item.referenced_bytes, 8);
        assert!(a.snapshot("alice", "home", "../bad", b"vfs:1").is_err());
        assert!(a.snapshot("alice", "home", "bad", b"not-vfs").is_err());
    }

    #[test]
    fn record_version_is_fail_closed() {
        let f = Fixture::new();
        let s = f.store();
        s.create("alice", "home").unwrap();
        let p = f.0.join("record-0001.json");
        let mut rec: Record = serde_json::from_slice(&fs::read(&p).unwrap()).unwrap();
        rec.body.schema = 2;
        rec.digest = sha(&serde_json::to_vec(&rec.body).unwrap());
        fs::write(p, serde_json::to_vec(&rec).unwrap()).unwrap();
        assert!(Store::open(&f.0, |_| true).is_err());
    }
}
