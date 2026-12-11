# VEX redesign, stage 8: VEX Connect

## Windows window

* **Mica (Windows 11)**: the Connect window is created transparent and follows Appearance > Window background like
  Settings and the Hub. It stays opaque until the native side confirms Mica; with Mica, cards keep a translucent veil.
  **Needs a check on Windows 11 hardware.**
* **Switch**: the on/off switch now says On or Off beside it (the label also toggles it) and is outlined when off, like
  the switches in Settings.
* **Status line**: "Listening on your network…" has a status dot (green while listening).
* **One accent per phone**: Send files… is the only accent button in a phone's row; Rename, Disconnect and Remove are
  quiet text buttons (Remove stays red). A disabled Send files… is a neutral fill instead of a faded accent, and still
  explains how to connect the phone.
* Buttons use a fill instead of an outline, cards use the larger radius, and a connected phone's dot is green (it was
  the accent).

## Android app (VEX Connect)

* The Daylight colours now match the desktop's, which were darkened in stage 1 for contrast: secondary and faint text,
  outline, success, warning and error. The dark scheme already matched.
* New JVM test `ContrastTest` (core/designsystem) checks both schemes against the same WCAG ratios the desktop uses
  (text 7:1, secondary text 4.5:1, faint text 3:1, label on accent 4.5:1, status colours) and that the shared values
  equal the desktop tokens. It runs in the Android CI workflow.
* Screens and behaviour are unchanged. **Needs a check on the phone** (OnePlus Nord CE 3 Lite): nothing has been tested
  on hardware.

## Tests

* New `tests/connect_redesign_ui_test.py` (6 checks): On/Off label and outlined switch, status dot, one accent action
  per phone, solid until Mica is confirmed (veil under Mica, Solid turns it off), no sideways overflow at 440 px in
  either theme, no page errors.
* Existing Connect suites unchanged and passing (connect 14, transfers 16, design tokens 31).
