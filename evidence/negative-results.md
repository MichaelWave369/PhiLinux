# Preserved negative results

Local R01 initially failed an explicit Rust lifetime check, fixed before merge. R03 and R10 Clippy rejected the endpoint signature; a shared alias preserved the lint and original tests. The R09 preflight test used a no-longer-allowlisted command after the public API switched to a fixed simulator. The repair narrowed the fixture to harmless echo without changing cross-workspace, cancellation or role checks. Browser test reruns used actual Chrome and a disposable loopback origin. No live guest or OS sandbox claims.
