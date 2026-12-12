# prompts/ — connector prompt pack (§5)

Lands in Phase 7 together with the connectors and the MCP server. Planned
contents (kept here so the phase gate is explicit):

- `system.md` — teaches ONLY the svgterm dialect: allowed elements/attributes
  (see SPEC.md "Dialect"), viewBox convention, <=1 decimal coordinates at
  terminal resolution, an id on every movable <g>, `animateTransform` or CSS
  @keyframes for motion, no filters, element cap.
- `fewshot/` — minimal valid examples per GenRequest kind
  (ImageToSvg / TextToSvg / TextToAnimatedSvg / EditScene).
- `repair.md` — the compact dialect-violation error format used by the
  streaming validator's repair loop.
