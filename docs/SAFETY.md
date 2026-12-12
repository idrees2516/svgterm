# Safety

svgterm processes untrusted input (recordings and logs from anywhere),
will one day consume neural model output, and produces files you will
open in a browser. The rules below are enforced in code and covered by
tests.

## Session-pipeline input limits

| Limit | Value | Where |
| --- | --- | --- |
| Input file size | 64 MiB | `svgterm-core::limits::MAX_INPUT_BYTES`, enforced in connectors |
| Events per session | 200,000 | `MAX_EVENTS`, enforced in every parser |
| Grid size | 500 x 500 | `MAX_COLS` / `MAX_ROWS`, clamped in `Grid::new` / `Terminal::resize` |
| Animated elements per SVG | 100,000 | `RenderOptions::max_elements`; overrunning returns an actionable error (`--static`, `--merge-window`) |
| Parser pending buffer | 4 MiB | `MAX_PENDING`; runaway OSC/CSI sequences are dropped and resynchronized |
| CSI parameter bytes | 64 | parameters beyond the cap are ignored |
| OSC buffer | 4 KiB | oversized titles are truncated |
| Single ttyrec record | 8 MiB | larger records are rejected |
| Numeric CSI parameters | clamped to 9,999 | no overflow in arithmetic |

## Dialect caps (svgterm-grammar, OPT-F7 — guards every input path)

| Limit | Value |
| --- | --- |
| Elements per document | 20,000 |
| Tree depth | 32 |
| Attributes per node | 64 |
| Path `d` data | 8,192 chars |
| Text nodes | 4,096 chars |
| `<style>`/`<metadata>` | 32,768 chars |

Rejected outright: `<script>` in any namespace; DOCTYPE/ENTITY at
document level; external references (`http(s)://`, `//`,
`url(http…`); `filter`; `url()` without `#`; unsafe CSS
(`expression`/`javascript`/`@import`); audio elements outside `<audio>`.
The same caps are shared by `svgterm-arena` (the scene graph cannot
express out-of-dialect trees). The player's own output is validated
against this dialect in CI.

## Output safety (SVG injection)

- Every text node and attribute value passes through `emit::escape`
  (`& < > " '`), so recorded terminal output can never inject markup.
  Covered by the `escapes_markup` test which renders `<script>&"'`.
- The output contains **no** `<script>`, no event handler attributes, no
  external references (no `xlink:href`, no remote fonts, no images). It
  is a closed SVG + SMIL document.
- Colors are resolved only from the static theme tables and the xterm-256
  table, or emitted as `#rrggbb` from clamped RGB values — no CSS
  injection vector.

## Parser robustness

- Incremental state machine with explicit states; malformed sequences
  (ESC inside CSI, unterminated OSC, invalid UTF-8) recover to ground
  state instead of looping or panicking.
- UTF-8 is decoded incrementally with `from_utf8`'s `valid_up_to`;
  invalid bytes become U+FFFD, never a panic.
- ttyrec endianness and record plausibility are validated before
  committing to a parse.
- Unsorted casts are stable-sorted rather than rejected (recordings in
  the wild sometimes wobble).

## Operational

- The tool performs no network access. The only I/O is reading the input
  file/stdin and writing the output file/stdout.
- Generation is seeded; identical seeds reproduce identical output, which
  makes regressions bisectable.
- Failures are errors with actionable messages, never silent truncation.
