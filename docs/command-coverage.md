# Declared command coverage

- [R01](r01-vfs.md): pwd, cd, ls (-la), mkdir, rmdir, touch, cat, cp, mv, rm, stat, chmod, modeled chown, ln -s, umask, head/tail (-n), find (-name literal). Direct browser plans are single bounded literal invocations.
- [R02](r02-shell.md): typed quotes, variables, supported conditionals and sequencing, echo, printf, env, true/false, which/type/help/history/clear.
- [R03](r03-pipeline.md): grep literals, fixed-field awk, constrained sed, wc, sort, uniq, cut, tr, tee, head/tail, virtual pipes and redirects. Browser transport uses a bounded serial buffer instead of threaded backpressure.
- [R04](r04-native.md): actual stdin SHA-256 and byte count, not an arbitrary executable. Git status is tested only in a synthetic CI checkout.
- [R05](r05-wasmtime-fixture.md): pinned fixture; fuel, memory, trap and guest epoch witnesses. Full WASI and arbitrary module dispatch are not supported.
- [R06](r06-jobs.md): simulated process and package state only; no host apt, process manager or service control.
- [R07](kernel.md): kernel doctor is unavailable without a separately approved verified runtime. No LINUX_EXECUTED output.
- [R08](r08-workspaces.md), [R09](r09-agent.md) and [R10](r10-integration.md): local workspace and interchange contracts; no physical host mounts, network or cross-repository dispatch.

Windows and Linux hosted checks and independent Chromium tests do not establish WaveLab behavior or approval for release.
