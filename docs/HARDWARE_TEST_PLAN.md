# VEX redesign: hardware test plan

Everything below needs the real devices. None of it has been tested on hardware yet; CI and the browser tests do not
count. Tick items off (and note anything odd) as you go. Builds: the `vex-windows-installer` artifact of the latest
green Windows CI run, and the `vex-connect-debug-apk` artifact of the latest green Android run.

## Laptop (ASUS TUF F15, Windows)

### Stage 3b: lyrics timing
First logs (Spotify, Brave) are analysed and fixed (docs/REDESIGN_STAGE3B.md). With the new build, re-record: a Brave
resume (the lyrics must not jump ahead and back), a Spotify restart while paused, and the scenarios not yet captured
(mid-song buffering, Windows Media Player, a 30 to 45 minute session, a speed change).

- [ ] Settings > Developer > Playback timing log: turn on.
- [ ] Play songs with synced lyrics in each player you use (Spotify, a browser, Windows Media Player, ...).
- [ ] Press **Line started** when you hear a line begin; include a pause, a seek and a buffering moment if you can.
- [ ] Turn the log off and share the CSV files (Show file).
- [ ] Brave: pause and resume a song: the lyrics must not jump a line ahead and then back.
- [ ] Spotify: pause, drag back to the start, and check the island shows the first line before pressing Play.

### Stage 3c: karaoke sweep
Details in docs/REDESIGN_STAGE3C.md. Open the lyrics tab: its footer says "word timing" or "line timing".

- [ ] Find a song whose footer says **word timing** (popular tracks on LRCLIB often have it). In Spotify and in a
      browser, the highlight travels letter by letter with the singer, without visible steps, in the collapsed pill
      and in the expanded lyrics.
- [ ] Nothing is lit before the first word of a line is sung; the line is fully lit when its singing ends.
- [ ] Pause, resume, seek back and change track in the middle of a word-timed line: the sweep follows immediately.
- [ ] A song whose footer says **line timing**: whole lines light at their time, with no sweep.
- [ ] Settings > Music & lyrics: animation speed changes only the fade; the sweep stays in time.
- [ ] Task Manager: CPU use stays low while a line sweeps.
- [ ] Hover the footer's "word timing" label: the tooltip shows the LRCLIB record and how many lines are word-timed.
      In a word-synced song (for example "We Don't Talk Anymore"), nearly every line should sweep, not just some.
- [ ] Glow: on a word-timed song, a bright white bloom (only lightly tinted by the accent) rides the sweep boundary,
      fades behind it and settles after the line; it is noticeable without looking closely, is not yellow with the
      Ember accent, and is not neon; nothing glows on "line timing" songs; check the dark and light themes and an
      album-art accent.
- [ ] Pause and resume in the middle of a sweeping line (not captured on 12 Dec; the laptop went to sleep).
- [ ] Glow drop-outs (16 Dec fix): with the timing log on, play The One That Got Away. The `lyrics` row reads
      `lines=55 word_lines=55`, and every sung line glows in the Music panel, the Lyrics tab and the pill. Where a glow
      is missing, the `glow` rows give the reason; `tools/timing_report.py` lists any faults per surface.

### Mica (Windows 11)
- [ ] Settings, Widgets Hub and VEX Connect windows show the Mica backdrop (desktop colour shows through softly).
- [ ] Text and cards stay readable over a bright and a dark wallpaper, in Dark and Daylight.
- [ ] Appearance > Window background > Solid turns Mica off immediately in all three windows; Mica turns it back on.
- [ ] On Windows 10 (if available) the windows look solid, with no transparent or black areas.

### Island and panels (stages 2 to 4, already approved for stage 2)
- [ ] Expanded panels: music, lyrics, notifications, clipboard, screenshot, widgets, transfers fit 540 x 300 at your
      size setting; nothing is cut off.

### Assistant (stage 7)
- [ ] With a real provider: the header picker switches provider; a provider without a key shows one error card with
      Open Settings.
- [ ] The message box grows to four lines; Enter sends, Shift+Enter adds a line; IME input (if you use one) does not
      send early.
- [ ] Copy on an answer puts the text on the clipboard.

### Widgets Hub (stage 6)
- [ ] With one or two widgets the suggestions appear and add a widget in one click.
- [ ] A Pomodoro card no longer makes other buttons invisible; customise mode keeps the timer readable.

### Quick Launcher, screenshot editor, clipboard (stage 9)
- [ ] Launcher: selection, the "Open / Copy / Ask / Search" hint, examples on the empty launcher, pin with the star
      and Ctrl+P, Show in folder, AI answers with formatting.
- [ ] Editor: tools, colours, crop, blur, undo/redo, Copy, Save, Save as; Save is the only accent button.
- [ ] Clipboard panel: hover shows Pin and Delete; pinned entries keep their pin and say "Pinned".

### VEX Connect window (stage 8)
- [ ] On/Off switch and label, pairing with the phone, Send files, Disconnect, Rename, Remove.

## Phone (OnePlus Nord CE 3 Lite)
- [ ] Install the latest debug APK; Daylight and Dark themes look right (the Daylight greys and status colours are
      slightly darker than before, for contrast).
- [ ] Pairing, sending files both ways, and the transfers screen still work.
