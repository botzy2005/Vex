# VEX redesign, stage 1: design foundations

Scope: design tokens and token consistency only. Layouts and behaviour are unchanged; later stages redesign the surfaces.

## Tokens (`src/styles/tokens.css`)

Three layers:

1. **Palette**: Ink (dark neutrals), Paper (light neutrals, a scale of its own), hues, and channel triples for `rgba(var(--x), a)`.
   This file is the only place in the app that holds literal colours.
2. **Roles** (`--vex-*`), defined once for dark and once for light. They are scoped by `data-theme`, so any subtree can switch:
   the island sets it on `.stage`, the Settings preview on `.vex-preview`, every other window on `<html>`.
   New roles: `fill`, `fill-strong`, `hover`, `highlight`, `elevated-2`, `line-strong`, `select`, `on-strong`, `danger-strong`,
   `danger-fill`, `danger-line`, `on-danger`, `on-ok`, `warn-line`, `info`, `record`, `media-scrim`, `island-top/bottom`.
3. **Surfaces**: the island surface tokens (`--fg`, `--chip`, `--edge`, ...) are now built from the roles instead of their own
   hard-coded dark and light copies.

`color-scheme` is deliberately not set on the root: on the transparent windows (island, launcher, overlay) it would give the
page Chromium's dark default backdrop. Opaque windows (Settings, editor) set it themselves.

Type: Segoe UI Variable Text for UI, Segoe UI Variable Display for page titles and large numerals, Cascadia Mono for code.
One scale: 10 (badges only), 11, 12, 13, 15, 19, 24, 28 and 40 (large numerals only). Line heights 1.2 / 1.3 / 1.45.
Radii: 4, 6, 8, 12, 16, 20, pill. Spacing: 2, 4, 8, 12, 16, 24, 32.

## Migration

* Every literal colour, pixel font size and pixel radius outside `tokens.css` was moved onto a token (117 colours, 118 font
  sizes and 95 radii across the island, Settings, Launcher, Connect, Hub widgets, editor, overlay and face stylesheets).
  Half-pixel sizes snap to the scale (12.5 → 13, 11.5 → 12, 10.5 → 11), so some text is up to 0.5 px larger.
* Spacing (padding and margins) is not migrated in this stage: snapping it now would move layouts, which this stage must not do.
  Each surface moves onto the spacing scale when its own stage redesigns it.

## Behaviour fixes found by the migration

* **Connect window ignored the appearance scheme** and stayed dark under Daylight; it also had no `--accent`, so its primary
  buttons and toggles drew no accent. It now follows the scheme and accent like the other windows.
* **Daylight with album art**: the cover backdrop used a dark scrim behind dark text. The scrim is now a scheme token.
* **Daylight error text** used pale pink on pink (`#ff9d96`), and several status colours (recording dot, done and failed
  transfer states, saved key) were dark-theme values. They now use the light role values.
* **Readable accents**: `readableAccent()` draws an accent unchanged when it reaches 3:1 on the scheme's surfaces, otherwise mixes it
  toward white (dark) or black (Daylight) just enough. Preset accents on their own scheme are drawn exactly as chosen; a pale
  album colour or a dark-theme preset accent used with Daylight is darkened. Applied to the island, the Settings preview, Hub and
  Launcher.
* Notification letter tiles used `size * 0.5` (9 px); they now use the type scale.

## Component primitives

`src/styles/components.css` and `src/shared/ui/primitives.tsx`: Button (primary, secondary, quiet, danger), IconButton (always
labelled; the label is also its tooltip), Tooltip (`data-tip`), Card, EmptyState, Spinner, ProgressBar (determinate, hairline,
indeterminate), ProgressRing, Kbd, Count, SearchField and Toast. Token-only, no glow, opacity and transform motion, reduced
motion respected. Nothing in the shipped windows uses them yet; each later stage moves its surface onto them.

`design.html` (development only, not in the production build) shows every role and primitive under all six presets.

## Tests

* `tests/tokens.test.ts` (runs in CI): no literal colours, pixel font sizes or pixel radii outside `tokens.css`; every referenced
  token exists; WCAG contrast of the role tokens in both schemes (text 7:1, secondary 4.5:1, hints 3:1, indicators 3:1, labels
  on fills 4.5:1, island glass); `readableAccent` keeps presets and reaches 3:1 for extreme colours.
* `tests/design_tokens_ui_test.py` (Playwright, dev server): every window follows dark and Daylight; rendered text sizes are on the
  scale; Connect draws its accent; the artwork backdrop keeps text readable in both schemes; transparent windows set no
  `color-scheme`; the component gallery renders all six presets.
* `tests/redesign_ui_test.py`: the Appearance Studio accent check now uses a colour that is readable on Daylight (shown exactly
  as chosen) and additionally checks that a pale one is darkened, because the preview mirrors the island's new accent rule.

## Not in this stage

* Mica for the rectangular windows: planned with stage 5 (main app), which redesigns those window surfaces. It needs a
  Windows 11 check in Rust and a transparent-background fallback for Windows 10.
* The island glow, header, sizes and motion: stage 2.
