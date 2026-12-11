# VEX redesign, stage 2: Dynamic Island shell

Scope: the island's frame: sizes, header, motion and rendering cost. Panel contents are stage 4 and lyrics are stage 3.

## Sizes

* **Collapsed**: idle stays a 34 px pill; every collapsed view with content is 38 px (it was 38 to 52 px depending on what
  showed). Widths are unchanged. The notification preview, screenshot confirmation, transfer pill and assistant face were
  fitted to 38 px.
* **Expanded**: one size for every tab, 540 x 300, times the existing size setting (it was 246 to 340 px by tab). Switching
  tabs no longer resizes the island or its window. Lists scroll inside it; the assistant fits without changes, including
  the error card.
* Collapsed slots: leading art or glyph sits concentric with the pill's end (7 px in), the text in the middle, a meter,
  number or button at the end. Without a cover there is no placeholder note any more; the art slot is simply absent.
  A widget status (running timer) shows its label with the time right-aligned in tabular figures.

## Header

* Section icons without the grouped pill background, each labelled with a tooltip (`data-tip`) and an accessible name;
  native `title` tooltips are gone from the header.
* Volume, Pin and Settings stay. **Quit moved into a More (...) menu**, so a stray click can no longer close VEX. The menu
  closes on Escape (without collapsing the island), an outside click, or choosing Quit. Quit is still in the tray menu.
* The drag handle at the bottom edge is kept: it moves the island (the audit in the redesign proposal wrongly called it inactive).

## Motion

* Size and corner radius keep the existing springs, which retarget from their current position and velocity, so an
  interrupted expand or collapse reverses smoothly (tested).
* New content fades in over 120 ms with a 6 px settle while the shell springs; tab switches cross-fade only.
  Outgoing content is removed at once rather than faded: keeping two copies alive for 160 ms would duplicate every view
  for the tests and for assistive technology, for little visible gain next to the spring.
* Reduced motion (Windows setting): the size snaps and content only fades. The Animations Off setting still turns all
  motion off.
* The decorative accent glow inside the expanded island is removed, and the glow around the status dot.

## Rendering cost

* One shared animation-frame ticker serves the active-line check, karaoke sweep and progress bar (was one loop each).
* While Auto-Hide has the island away, frame loops stop entirely (the window is still on screen, so the browser would keep
  painting at full rate) and resume when it returns. Idle with nothing playing requests no frames at all. Both are tested
  by counting `requestAnimationFrame` calls.

## Bug found and fixed

The island used `overflow: hidden`, which can still be scrolled: when a button had focus while the island changed width,
the browser scrolled the island sideways and every later view sat off-centre (43 px in the test). It is `overflow: clip`
now, which cannot scroll; the shell test checks `scrollLeft` stays 0.

## Tests

* `tests/island_shell_ui_test.py`: idle size and zero frames when idle; no glow layer; no placeholder art; every collapsed
  view 38 px with nothing outside the pill; every tab 540 x 300 with no resize during a switch; labelled header without
  native titles; the More menu (focus, Escape, outside click, Quit); interruptible expand and collapse; frames stop while
  hidden and resume; reduced motion snaps and fades.
* `tests/logic.test.ts`: fixed expanded size for every tab, 34/38 collapsed heights, size scaling and radii.
* Updated expectations for the new sizes: transfer pill 46 to 38 px (`logic.test.ts`), music and lyrics tab heights
  246 and 274 to 300 px (`redesign_ui_test.py`, `ui_test.py`). Nothing else was relaxed.
* The test backend counts Quit calls (`__harness.quitCalls`) so the menu can be tested.
