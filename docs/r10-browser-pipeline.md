# R10: browser-equivalent pipeline transport

Native hosts still use R03's bounded synchronous-channel transport.
The wasm32 build uses a separate bounded serial transfer between stages,
reusing the same transforms, parser, virtual state transaction and limits.
It does not start threads, use network access, or read wall-clock time from
the pipeline. Browser mode does not claim asynchronous streaming or
backpressure telemetry: each receipt records `BOUNDED_SERIAL_BUFFER` and
an absent backpressure wait count. It cannot interrupt a browser event loop
during evaluation; a separate Worker/supervisor is needed for asynchronous
UI cancellation. Boundaries here are application-level, not containment of
arbitrary executable payloads.

`supports(source)` validates static pipeline grammar and known command
names only. `direct_argv(source, allowed)` independently parses a single
literal, allowlisted direct VFS command with no expansions, assignments,
redirections or pipeline; the caller must still authorize its argv and
apply VFS path rules. No path silently falls back to another backend.
