# R06 · Virtual jobs and fixture packages

Use `jobs::Runtime` for virtual jobs and `jobs::catalog` for two bundled packages.
No OS process, shell, guest, real package manager, package scripts, or network are
used. A simulated PID is local to its Runtime; never pass it to a host process API.
Run `cargo test --locked jobs::tests` to verify the model.

Queue validates a virtual deadline and a finite request. Start acquires workspace
exclusivity and shares a 16-unit synthetic reservation pool. Cooperative advance
moves each running job one unit per tick. When work and the deadline coincide,
the deadline wins. TERM holds reservations during one virtual cleanup tick; KILL
releases the modeled reservation immediately. Queued time counts toward deadline.
Wait is a poll, not a blocking host primitive.

The strictly parsed, bounded event checkpoint can restore through validated replay.
Interrupted jobs are conservatively retired on cold recovery, and in-flight
package staging is rolled back; committed package metadata survives. Checkpoints
are not authenticated by this module and must be held by a trusted caller.
Install stages bounded fixture metadata and publishes it only on explicit commit.
Catalog entries carry SHA-256, size, license, provenance, version and
simulated-only backend. The module is single-threaded and in-memory; callers
must supply durable storage and are responsible for concurrency control.
