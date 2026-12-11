# VEX redesign, stage 6: Widgets Hub

## Window

* **Mica (Windows 11)**: the Hub window is now created transparent and follows Appearance > Window background like the
  Settings window. It stays opaque until the native side confirms Mica, so Windows 10, a failed request or Solid look
  exactly as before. **Needs a check on Windows 11 hardware** (the browser tests only cover the page's side).
* **One accent button at a time**: Add widget is the accent button; while customising, Done is. Header buttons use a
  fill instead of an outline.
* **Suggestions on a sparse board**: with one or two widgets on the dashboard, an "Add to your dashboard" section lists
  up to six widgets that are not on it yet (title, one-line description, icon). One click adds the widget and saves the
  layout. The section is hidden with three or more widgets, while customising and while the gallery is open.

## Cards

* Titles are sentence case at body size in the text colour (they were small uppercase captions).
* No drop shadow; the surface and hairline do the separation. Customise mode marks cards with a dashed outline.
* Gallery icons are neutral instead of accent-tinted, so the accent stays on actions.

## Fixes found while redesigning

* **Invisible primary buttons**: the Pomodoro widget's stylesheet styled every `.hub-btn.primary` in the window with its
  own phase colour, which is undefined outside the Pomodoro card. Once a Pomodoro card had loaded, Add widget, New note,
  Add city and the Countdown Start button lost their background (invisible in Dark). The rule is now scoped to the
  Pomodoro card.
* **Pomodoro in customise mode**: the size row left the timer too little height, so the numerals spilled over the ring
  and the phase label was clipped. With little height the card now drops the session dots and uses smaller numerals.
* **World clock test race**: the test reset its saved data while the widget's 400 ms debounced save from the previous
  step was still pending, so the reset was sometimes overwritten. The test now lets pending saves land first (the
  widget behaviour is unchanged and the check is as strict as before).

## Tests

* New `tests/hub_redesign_ui_test.py` (10 checks): one accent button, suggestions add in one click and persist,
  suggestions hide on a full board / while customising / with the gallery open, sentence-case titles and no shadow,
  dashed outline when customising, Pomodoro colour stays inside its card, Pomodoro fits while customising, solid until
  Mica is confirmed and Solid turns it off, no sideways overflow in either theme at 1100 and 720 px, no page errors.
* All existing hub and widget suites still pass unchanged (hub 37, pomodoro 21, notes 17, countdown 14, world clock 14,
  calendar 11, system monitor 8).
