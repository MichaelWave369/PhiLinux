# R03: virtual pipes and data utilities

`pipeline::execute` runs the typed R02 grammar with local bounded pipes,
variables, virtual file redirection and wildcard arguments. It spawns
Rust threads only, not host processes. Pipes transfer byte frames through
a fixed-size synchronous channel; full channels backpressure producers.
Each receiving stage buffers up to the configured byte ceiling before
its transformation; `sort`/ `tail` necessarily consume the full bounded
input. This is bounded in-memory transport, not a claim of POSIX process
streaming or a streaming sort. Cancellation is polled between frames and
where applicable individual rows and before commit; it is cooperative,
not a wall-clock or OS sandbox facility.

The selected program prepares against cloned VFS and shell state. Writes
go only to the VFS API and are merged in pipeline stage order, including
when multiple stages target the same virtual file. A structural refusal,
size exhaustion, VFS error or cancellation leaves the caller's original
state untouched. `<` overrides that stage’s piped input; an overridden
pipe is drained. `>` and `>>` divert stdout; `2>` diverts stderr only.
No fd duplication, redirection fan-out, shell substitution, heredocs, or
runtime shell reparse. POSIX open/truncate timing and SIGPIPE are not
emulated. A successful completed command with nonzero exit status
still may leave a virtual write, consistent with the documented model.

Default pipeline status comes from the last stage; optional `pipefail`
uses the rightmost nonzero stage. Every stage records independent exit
status and byte counts, frame-transport statistics, and SIMULATED
classification. Backpressure wait counts are scheduler-dependent
telemetry and not a deterministic identity or pass criterion. The first stage receives EOF unless `<` supplies bytes.

Unquoted literal `*` and `?` match virtual paths only, do not cross a
slash, and are sorted; no-match and oversize expansion are refusals. Quoted
wildcards and bytes from variable expansion stay literal. No bracket
ranges, dotfile special cases or filesystem traversal are inferred.

The bounded stdin-only utility subset is:

- `grep [-F] PATTERN`: literal bytes, exit 1 on no match.
- `sed 's/old/new/[g]'`: ASCII alphanumerics, spaces, hyphen or underscore
  in literal search/replacement; UTF-8 input, no regex/evaluation.
- `awk '{print $1}'`, `'{print $2}'`, `'{print NF}'`: UTF-8 whitespace
  fields only; no language interpreter.
- `wc [-l|-w|-c]`: the default shows line, word, byte counts.
- `sort`, `uniq`: bytewise lines, including binary bytes; normalized LF.
- `cut -d X -f N`: one ASCII delimiter, field 1–128.
- `tr FROM TO`: explicit equal-length unique ASCII mapping, no ranges.
- `tee [-a] PATH`, `head [-n N]`, `tail [-n N]`: VFS-only `tee`,
  byte-preserving head/tail up to 1,024 requested lines.

## Linux reference controls

Independent direct-argv host comparisons, under `LC_ALL=C` on the build
host, matched the fixture outputs: grep selected 14 bytes; sort/uniq/awk
isolated `3\n`; wc emitted `2\n`; cut/sed/sort yielded
`apple\nplum\n`; head/tr preserved NUL (`41005a0a`); no-match grep
returned 1 with no output. These checks cover only named fixtures, not
POSIX conformance, and the virtual pipeline itself never invokes them.
