# VEX redesign, stage 10: final QA and optimisation

## Accessibility audit (axe-core, every surface, both themes)

46 surfaces audited: every Settings page, the Widgets Hub, VEX Connect, the Quick Launcher (empty and with results),
each island tab and the screenshot editor, in Dark and Daylight. Before the fixes, 28 of them had serious or critical
issues; now none do.

* **Contrast**: the Settings sidebar group labels, empty notes, the launcher's helper line and the secondary text on
  the launcher's selected row were below 4.5:1 (faint text at 11 to 12 px). They now use the secondary text colour
  (and a lifted mix on the selected row). The faint colour itself is unchanged (it stays for large or decorative text).
* **Seek slider**: the island's progress bar is a slider but had no value; it now reports its position and duration
  (`aria-valuenow`, "1:02 of 3:20"), updated at most once a second with the visible time.
* **Launcher list**: the empty launcher's example buttons sat inside an element announced as a list of options; the
  list role is now only present when there are results. The pin star and "Show in folder" inside a result are
  pointer shortcuts (their keys, Ctrl+P and Shift+Enter, are in the footer), so they are no longer nested buttons
  inside an option.

## Clean-up

* Removed the unused microphone icon (the voice button was removed in stage 7) and two unused CSS selectors.
* Production build checked (`vite build`): every window builds; per-window bundles are split as before (largest app
  chunk 85 kB, 26 kB gzipped).

## Hardware test plan

* New `docs/HARDWARE_TEST_PLAN.md`: a checklist for the laptop and the phone covering every stage, starting with the
  Stage 3b timing logs. None of it has been performed yet.

## Tests

* New `tests/accessibility_ui_test.py` (49 checks): no serious or critical axe violations on the 46 surfaces, the
  seek slider reports its value in both themes, and every surface was audited. axe-core 4.10.2 is a new dev
  dependency (test only; not shipped).
* Full suite, vitest and the vex-core tests pass.
