# VEX redesign: hardware test plan

Everything below needs the real devices. None of it has been tested on hardware yet; CI and the browser tests do not
count. Tick items off (and note anything odd) as you go. Builds: the `vex-windows-installer` artifact of the latest
green Windows CI run, and the `vex-connect-debug-apk` artifact of the latest green Android run.

## New since the redesign (none of this has been tried on a real PC yet)

A build machine starts the real app on Windows, presses its shortcuts and photographs the screen, but it has one small
display, no player, no phone, no graphics card to speak of and nobody who looks at how it moves.

### First, before installing
- [ ] Copy `%APPDATA%\com.vex.desktop` somewhere safe. The new version keeps your settings, but this makes going back easy.
- [ ] Install over the old version: settings, notes, timers, chats and paired phones are all still there, and the
      introduction does **not** appear (it is only for new users).

### First start and settings
- [ ] For a new Windows user (or with that folder renamed while VEX is closed): the introduction opens after the island.
      Every choice in it takes effect at once; Skip or closing it counts as done, and it does not come back. Its title bar
      is dark or light like the page.
- [ ] General > Introduction > Show it again works.
- [ ] Settings: type `lyr` in "Find a setting", arrow down, Enter: the right page opens and the row lights up.
- [ ] Give another program one of VEX's shortcuts first (for example PowerToys Run on Alt+Space), then start VEX: a notice
      says which shortcut is taken, and choosing another one works without a restart.

### Backup and recovery
- [ ] Data & backup > Save, then change the theme, delete a note and a routine. Open the backup: it says what is inside.
      Restore: all three are back. Undo: they are gone again.
- [ ] Close VEX, open `settings.json` in Notepad, delete half of it, save. Start VEX: it says it went back to the version
      before, and the settings are the previous ones, not the defaults.

### Start, memory and coming back
- [ ] Settings > Developer > "This start of VEX": note both numbers after a cold start (just signed in) and a warm one.
- [ ] Press Alt+Space within a second of starting VEX: the launcher opens, a little late, and only once.
- [ ] Task Manager after five minutes untouched: note VEX's memory (open its group) and that its CPU is 0 to 0.2%.
- [ ] Task Manager > Details: end one of the `msedgewebview2.exe` processes under VEX. The island or window comes back by
      itself within a few seconds. `vex.log` in the data folder says so.
- [ ] Sleep and wake, lock and unlock, unplug a display: the island is where it belongs and still reacts.

### Search (Alt+Space)
- [ ] Typing finds apps, files, recent files, open windows, notes and clipboard entries; the preview on the right matches.
- [ ] The highlight glides between rows and rows slide to new places without stutter while typing fast.
- [ ] Ctrl+Space on a picture, a long text file and a folder: a large preview; the arrows go on to other results; Esc back.
- [ ] Hold Ctrl: numbers 1 to 9 appear; Ctrl+2 opens the second result. Ctrl+Up and Down jump between groups.
- [ ] `lock`, `mute`, `volume 30`, `wifi settings` and `245 * 18` do what the row says.
- [ ] `timer 10 min tea` starts a timer and it appears on the island; `note …` saves a note.
- [ ] Ctrl+K on a desktop app: Run as administrator shows the Windows prompt, and "No" there says so quietly.
- [ ] Ctrl+K on a picture or a copied picture: Look at it with Lens. On copied text: Add to notes, and with the AI on for
      the clipboard Explain, Summarise and Translate. "Continue in the assistant" carries the answer over.
- [ ] Running apps: End asks first and closes the right app.

### Lens (Alt+L)
- [ ] Alt+L freezes the screen. The window under the pointer is outlined: click takes it, Tab goes through the windows,
      Enter takes the marked one, or the whole screen when none is marked. Dragging still draws an area.
- [ ] With two displays, also at different scales: the area is the one you drew, and the window stays on that display.
- [ ] The Lens window is there at once after selecting (note roughly how long it takes, also the first time after a start).
- [ ] Point at a word in the picture: click takes it, double-click its line, dragging takes a range. The marks lie exactly
      on the letters, also at 125% and 150% scaling. Copy, Search and Translate use only what is marked.
- [ ] Draw a box on the picture ("part"): questions are then about that part only.
- [ ] Text is read correctly from a photo, a video frame and small text. A QR code has a mark on the picture and shows its
      address before opening it.
- [ ] With an online provider Lens asks before sending a picture. With Ollama and a vision model it answers without asking.
- [ ] An answer: Stop, Answer again, and the suggested follow-ups work. An answer that fails can be tried again.
- [ ] Closing the window forgets the picture. "Continue in the assistant" keeps the conversation.
- [ ] A screenshot's and a copied picture's Lens button in the island open exactly that picture.
- [ ] Settings > Lens says what works now and what needs a key. "Set up" leads to the assistant's settings.
- [ ] Optional: save a Google Cloud Vision key in Settings > Lens. "Check" says that Google accepts it, and "Find on the web" gives matches.

### Everyday
- [ ] Starting VEX a second time brings up the running one.
- [ ] General > Start with Windows works after a sign-out; if Task Manager has it disabled, the page says so.
- [ ] Copy text from a screenshot; Use as and AI actions on a clipboard entry.
- [ ] System monitor: graphics and disk load look like Task Manager's.
- [ ] A routine opens its apps, and a trigger (a time, an app opening, plugging in) starts one once, not twice.
- [ ] All windows open and look right (the pages now have a strict content policy).
- [ ] Daylight: buttons and the accent are clear, also with a pale accent or album cover.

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
- [ ] The welcome screens describe pairing and file transfer; Home shows the connection in large type.
- [ ] Install the latest debug APK; Daylight and Dark themes look right (the Daylight greys and status colours are
      slightly darker than before, for contrast).
- [ ] Pairing, sending files both ways, and the transfers screen still work.
- [ ] Home while connected: Send files opens Android's picker and the transfer runs; "Recent" lists the last three.
- [ ] A file sent from the PC shows a card on Home; tapping it leads to Accept and Decline.
- [ ] Pair: refuse the camera twice, then Open Android settings, allow it, go back: scanning starts by itself.
- [ ] Share a photo from the Gallery while the PC is off: it waits, and can be sent once VEX is open on the PC.
- [ ] Devices: Rename, Disconnect and Remove are in the menu with three dots; Reconnect appears after disconnecting.
- [ ] Start sending a large file, switch the phone's Wi-Fi off and on, and send again as soon as it reconnects: the second
      transfer finishes and is not ended by the first one's "connection was lost".
