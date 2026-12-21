# R08 · Virtual workspace snapshots

`Store::open` takes an existing dedicated application-owned directory and a
validator function, for example `|b| Vfs::from_bytes(b).is_ok()` where the VFS
API is available. The host authenticates actor names and protects this directory
from direct editing. Logical identifiers are not paths. A trusted owner can grant
one named participant read access to an exact snapshot, not the entire workspace.
Restore returns validated bytes; it does not overwrite a running workspace.
Fork creates a target snapshot reference in an existing workspace of the actor.
Diff reports differing byte positions, not a semantic filesystem diff.

One process-advisory lock around replay and mutation serializes cooperating
writers. Record content is hashed and chained. A fully written temporary record
is synchronized and renamed into the contiguous journal. Unix also syncs the
directory. Windows power-loss durability is unqualified. Orphan temporary files
are ignored, not removed. Use an externally retained `head()` witness and
`check_head()` to detect suffix rollback; the chain alone cannot detect rollback
of the final suffix or defend against a privileged journal rewrite.

Payloads are deduplicated while referenced. Pruning removes the exact logical
snapshot and its grants, and releases in-memory payload only when all references
end. The append-only log retains historical bytes; there is no physical purge or
compaction. Maximum 256 journal records, 16 KiB per blob and 64 KiB of distinct
active content per workspace. Only schema 1 is accepted; migration of unknown
versions is not implemented and fails closed. No guest disk/memory, host process
checkpoint, cloud sharing, or cross-backend restore is implied.

Run `cargo test --locked workspaces::tests` from the crate.

CLI: explicitly create a dedicated empty local directory. `philinux workspace create DIR desk`, `philinux vfs initial > before`, `philinux snapshot create DIR desk first < before`, `philinux snapshot restore DIR desk first > after`. Compare the bytes before deleting or moving any source file. The trusted operator selects DIR; no agent request can choose this path and the store is not designed for concurrent hostile local directory modifications.
