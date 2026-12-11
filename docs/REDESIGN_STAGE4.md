# VEX redesign, stage 4: expanded island panels

Scope: the panels inside the expanded island (Music, Lyrics, Assistant, Notifications, Clipboard, Screenshots, Widgets,
Transfers) at the fixed 540 x 300 size. The assistant's conversation itself (messages, composer, errors) is stage 7.

## One header

Every panel now starts with the same header row (`PanelHeader`): its title, an optional quiet detail (count or state),
then its actions on the right as quiet buttons.

* **Notifications**: "Notifications" with the count ("3", "2 new", "5 · 2 new"); Mark all read and Clear all.
* **Clipboard**: "Clipboard" with the recording state; Clear.
* **Screenshots**: "Screenshots"; Select area, Window, Full screen; Clear.
* **Widgets**: "Widgets"; Open Hub.
* **Transfers**: "Transfers" with "N active"; Open VEX Connect (moved up from an underlined link at the bottom).
* **Assistant**: the chat's title (or "Assistant") with the provider and model chip; history and new chat as labelled
  icon buttons with tooltips.

Actions that cannot do anything are left out instead of shown disabled: Mark all read appears only with unread
notifications, Clear only when there is something to clear.

## One empty state

Every empty panel uses the shared empty state from stage 1: an icon, a one-line title, one short sentence, and at most one
action (Nothing playing, No notifications, Notifications are off, Clipboard history is off, Nothing copied yet, No
screenshots yet, No pinned widgets, No transfers right now).

## Music

The Music tab now uses the same top row as the Lyrics tab: cover, title and artist, then the playback controls on the
right; the lyric stage fills the middle and the timeline sits at the bottom. Switching between Music and Lyrics keeps
the cover, titles and controls in place (tested within 10 px). The large cover and the glow under the progress bar are
gone; the cover's colours still tint the panel when the artwork backdrop is on.

## Cost

The progress bar writes to the page only when it visibly changes (a 0.1% step, under half a pixel at the panel's width,
or a new second): for a 200 s track about five writes a second instead of one per frame.

## Tests

* `tests/island_panels_ui_test.py` (new): one titled header per panel and no disabled header actions; shared empty
  states; actions appear once they can act; every panel fits the fixed island with content; Music and Lyrics share the
  now-playing row; progress-bar writes per second; titles follow Daylight.
* `tests/ui_test.py`: the clipboard check that expected a disabled Clear button now expects no Clear button once nothing
  is left to clear (the action is hidden instead of disabled).
