# ΦLinux Terminal foundation

Node 22.12+ with the checked-in npm lockfile. Run `npm ci --ignore-scripts`, `npm test`, and `npm run build` from `apps/terminal`. Serve the generated `dist/` through a local static server; ES modules are not promised over `file://`. R00 has no runtime bridge and intentionally submits no command. Host/guest capability detection and enforcement are distinct from rendering this shell.
