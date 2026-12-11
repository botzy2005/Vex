# VEX redesign, stage 9: utilities (Quick Launcher, screenshot editor, clipboard)

## Quick Launcher (full visual redesign; behaviour and shortcuts unchanged)

* **Selection** is a neutral raised fill. The accent bar and accent ring are gone; the accent now marks only the search
  caret, the selected row's Enter keycap and AI.
* **The selected row says what Enter does**: Open, Copy (calculator, time, date), Ask (AI), Search (web) or Run, with
  a keycap. Pin and Show in folder still appear on the selected or hovered row.
* **Sections** are sentence case at small size ("Applications", "Recent", "Pinned") instead of tracked capitals.
* **Search field**: taller, accent caret, separated from the results by an inset hairline.
* **Empty launcher**: the example commands are buttons; choosing one types it into the search box (focus stays in
  the box). Kind badges are quiet fills without outlines.
* **Footer**: status (errors, indexing) on the left, keys on the right as keycaps ("Open ↵", "Pin Ctrl P").
* **AI answers** render Markdown (the assistant's renderer: lists, bold, code with Copy); Copy answer still copies the
  original text. The heading has the AI mark; errors use the danger fill. Buttons are fills, not outlines.

## Screenshot editor

* One stylesheet layer: the three stacked override blocks are folded into single rules (same classes and layout).
* **One accent**: Save is the only accent button. The chosen tool is a raised neutral with a hairline (like the
  segmented controls in Settings) instead of an accent block; the chosen colour swatch has a ring in the text colour.
* The status line uses the secondary text colour; errors stay red.

## Clipboard (island panel)

* Entries are rows rather than boxed cards; a row fills on hover or keyboard focus.
* Pin and Delete appear on hover or keyboard focus. A pinned entry keeps its pin visible, has a filled background and
  says "Pinned" in its detail line (the accent edge bar is gone).

## Tests

* New `tests/utilities_redesign_ui_test.py` (12 checks): examples fill the search box, neutral selection, the Enter
  hint per kind, footer layout, sentence-case sections, Markdown answers with Copy copying the original text, Daylight
  selection, the editor's single accent and tool selection, clipboard actions on hover or focus, pinned entries.
* Existing suites unchanged and passing: launcher 52, screenshot UI 26, design tokens 31, vitest 382.
