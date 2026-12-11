# VEX redesign, stage 5: main application (Settings window)

## Window

* **Sidebar** in three labelled groups (Island: Appearance, Island, Music & lyrics; Features: Assistant, Notifications,
  Clipboard, Screenshot, Launcher, Phone; System: Developer, About), each with an icon. The current page has a filled
  background and its icon in the accent; the accent bar and the second highlight are gone.
* **Page header**: every page now has one title and a one-line description, drawn by the window (pages no longer carry
  their own `h2`).
* **Settings as cards**: each setting is its own card (as in Windows 11 Settings) with the label and hint on the left and
  the control in a shared 300 px column on the right; a wider control (the assistant face picker) widens only its own
  card. Section headings (15 px semibold) now sit above the cards and are larger than the settings under them. Below
  760 px the cards stack.
* **Controls**: dropdowns stay native (keyboard, screen readers, Windows' own list) but their closed state matches the
  other inputs (32 px, chevron, hover and focus ring). Toggles are outlined when off and filled with the accent when on.
  Segmented choices mark the chosen option with a raised surface instead of an accent flood. Buttons hover with a fill
  instead of turning accent. Slider values are shown in the text colour, not a pale column.
* **About** now describes what VEX does today and exactly when it uses the network; the out-of-date roadmap line
  (which mentioned voice) is gone.

## Mica (Windows 11)

* New setting **Appearance > Window background: Mica / Solid** (default Mica; existing settings files get the default).
* The Settings window is created transparent and asks the native side for Mica with the dark or light tint that matches
  VEX's theme (not the Windows one). The page keeps its opaque background until Mica is confirmed, so Windows 10, a
  failed request or Solid look exactly like before. With Mica, the sidebar shows the backdrop and the content pane keeps
  a light veil so the cards stay readable.
* Native side: `material::window_material` (via `window-vibrancy`, already part of the Tauri build) only accepts the
  Settings, Hub and Connect windows; the Hub and Connect windows adopt it in their own stages (6 and 8).
* **Needs a check on Windows 11 hardware**: the Mica path cannot be exercised on the Linux CI machine or in the browser
  tests (they test the page's side: solid until confirmed, the tint request, and Solid).

## Appearance Studio

* The preview sits on a neutral desk (dark or light by theme) instead of the purple and orange wallpaper.
* Preset cards show their own scheme: a dark or light card with that scheme's island, the accent only as the island's
  dot and progress line.

## Tests

* `tests/settings_shell_ui_test.py` (new, 11): grouped sidebar with icons and current page; one header per page, no
  sideways overflow, controls aligned; shared 300 px control column; headings larger than labels; native dropdowns
  styled; toggles; solid until Mica is confirmed; Mica tint follows the theme and Solid turns it off; neutral studio and
  scheme-true preset cards; stacking at the minimum width.
* `crates/vex-core` settings: the new `windowMaterial` value round-trips with defaults (existing settings tests).
* The test backend can pretend Mica is supported (`__harness.setMicaSupported`) and records material requests.
