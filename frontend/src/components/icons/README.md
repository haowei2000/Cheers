# Cheers icon library

This directory is the single Web entry point for icons. Product code imports
from `@/components/icons`; it does not select a second glyph for an existing
semantic meaning.

| Folder | Owns | Rendering source |
|---|---|---|
| `brands/` | Third-party identity marks and agent-brand matching | Official SVG artwork / Simple Icons paths |
| `actions/` | Common action names, shared utility glyphs, presentation, and accessible labels | Lucide behind `action-icons.ts` |
| `features/` | Cheers product concepts such as bot, fleet, session, collection, and annotation | Cheers 24-unit editorial grid |
| `tracing/` | Tool families, lifecycle events, approvals, failures, and status tones | Lucide |

Rules:

- Brand marks identify an external product; they never replace operation or status icons.
  Product code uses a stable `BrandKey`; aliases are only for avatar fallback discovery.
- Login providers, external agents, and desktop openers are all adapted in `brands/`.
  Product code supplies a stable key; theme treatment and unknown-key fallback stay in
  the brand layer rather than being redrawn by a feature.
- Login-provider marks distinguish `supported` from `iconOnly`. Adding artwork never
  implies that an OAuth route or login button exists.
- `acpAgentBrandKeys` identifies brands confirmed by the ACP Agents directory; it is
  metadata, not a second icon registry.
- Product and feature code never imports `lucide-react` directly. Shared glyphs come
  from `actions/action-icons.ts`; semantic controls select their icon and presentation
  by `action + context`, through `ActionButton`.
- Selection and command-menu triggers use `DropdownIndicator`; disclosure chevrons
  remain separate because expanding content is not choosing an option or command.
- Feature icons have one semantic mapping and use `ContentSize` (`14 / 16 / 20px`).
- Trace icons route from the Gateway-owned event type; payload titles do not select glyphs.
- Icon-only controls require an accessible name. Color is never the only status signal.
- iOS keeps SF Symbols, but mirrors the same semantic names in
  `ToolPresentation.swift` and the native action registry.
