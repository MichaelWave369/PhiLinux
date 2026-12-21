# R07: embedded Linux boundary

**UNAVAILABLE / NOT_EXECUTED.** This module constructs a nonexecuting,
fixed-argument launch plan and checks a bounded mock lifecycle. It does not
claim a live Linux kernel, Windows execution, guest process cleanup, filesystem
confinement, enforced quotas, or a guest-side ELF run. It never spawns a process,
opens an image, establishes a transport, or changes host features.

The plan binds an independently approved run, image, emulator and ELF
fixture, then requires matched preflight identity, an unprivileged host-owned
scope, private transport, read-only base, unique overlay and enforceable resource
limits. All are inputs to the planner, not enforcement or attestation. The fixed
proposed arguments disable networking, the monitor, display and USB, remove
default devices, select TCG and use a fixed relative overlay name. The future
adapter must create and verify the separately pinned backing chain and safe
isolated working directory, restrict inherited handles, enforce quotas, supervise
unprivileged teardown, and qualify the guest-side protocol before executing any
plan. Standard I/O in the plan means a host-owned private pipe, not an interactive
host shell or a socket.

Fixture matching requires Linux/x86_64 boot identity, exact run, boot and session,
a fresh-per-session nonce, operation, request, exit status, both output digests
and the pinned ELF identity when applicable. The boot, response and transport
construction here are synthetic, never proof of authenticity or execution.
Exact clocks and a finite seen set prevent replay within one fixture session;
cross-process replay/nonce creation require the future trusted live adapter.

To qualify live capability: separately authorize one exact installed emulator,
one vetted licensed boot image, and the guest fixture. In a proven throwaway
environment verify identities, actual containment and resource limits, cold boot
with authenticated private endpoint, run the four bounded fixture operations,
retain scoped receipts and prove teardown. Do not broaden authorization or
claim support based on a boot banner, a mocked nonce echo, or CI compiling code.
