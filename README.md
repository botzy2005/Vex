# VEX — a free Dynamic Island for Windows

A floating pill at the top of your screen that expands into a music player with synced lyrics and an AI assistant.
Built with **Tauri 2 (Rust) + React/TypeScript** (WebView2). MIT licensed. See `NOTICE.md` for provenance — this is an
independent project, not affiliated with Notchify, Fenn or any other app.

It also searches the whole PC, reads and translates what is on the screen, keeps notifications, clipboard and screenshots
at hand, runs small widgets and routines, and sends files to and from an Android phone.

> Every push is built and tested by GitHub Actions on a real Windows runner, which also produces the installer. What
> only a real PC or phone can confirm is listed in `docs/HARDWARE_TEST_PLAN.md`.

## What it does

| | |
|---|---|
| **Island** | What is playing, with controls and synced lyrics (word by word when the lyrics have word timing), notifications, timers, transfers and the assistant. |
| **Search** (Alt+Space) | Apps, files, recent files, windows, Windows settings, clipboard, notes, calculations, unit conversions, timers, system actions and AI commands in one box. Everything but web searches and AI commands stays on this PC. |
| **Lens** (Alt+L) | Select a part of the screen: copy its text, open its QR code, translate it, or ask about it. Reading text and codes happens on this PC. A picture goes to an online provider only after you agree. |
| **Screenshots** (Ctrl+Alt+S) | Area, window or screen, with an editor: arrows, shapes, text, blur, crop. |
| **Clipboard history** | Off until you turn it on. Passwords from password managers are always skipped. |
| **Widgets** | Pomodoro, countdowns, notes, calendar, world clock and system monitor. |
| **Routines** | Open several things at once, by hand or when something happens. |
| **VEX Connect** | Pair an Android phone and send files both ways over your own network, encrypted, without an account. |

## Run it on Windows 10/11 (x64)

1. Install [Rust](https://rustup.rs) (MSVC toolchain; the installer will offer the Visual Studio C++ Build Tools),
   [Node.js 20+](https://nodejs.org), and make sure the WebView2 runtime is present (it ships with Windows 11 and current Windows 10).
2. In this folder:
   ```powershell
   npm install
   npm run tauri dev        # run with live reload
   npm run tauri build      # produce the installer
   ```
   The installer lands in `target\release\bundle\nsis\VEX_0.1.0_x64-setup.exe` (per-user install, no admin rights; uninstall from Windows Settings).

The island appears at the top-centre of your primary display. **Hover** it (or click it, or press **Ctrl+Alt+I**) to expand.
The tray icon opens Settings and the other windows. Every shortcut can be changed or turned off in Settings.

## Try the interface without Windows
`npm install && npm run dev:browser` opens the real UI in a browser with a clearly-labelled **simulated** player (drive it from the
console via `window.__harness`). This harness is for development/testing only and is not in the shipped app.

## AI assistant
Open the island's **✦ Assistant** tab and chat. Set it up in **Settings → Assistant**:

- **Ollama (local, free):** VEX uses the Ollama you already have (default `http://localhost:11434`). It detects whether Ollama is running,
  lists the models *already installed* and lets you pick one. VEX never installs Ollama or downloads a model. No models yet? Run e.g.
  `ollama pull llama3.2` yourself.
- **OpenAI, Google Gemini, OpenRouter, Anthropic Claude, or any OpenAI-compatible server (LM Studio etc.):** choose the provider, paste
  your API key, press **Test connection**, pick a model. Keys are stored in **Windows Credential Manager**, not in VEX's settings file,
  and are never sent back to the UI.
- Replies stream in, are rendered as Markdown, and follow-up questions keep the conversation. **Stop** ends an answer early.
- Chats are saved on this PC (`chats.json` in VEX's data folder) and reopen after a restart; **History** (clock icon) lists, reopens,
  and deletes chats, and Settings can clear them all. Only the current chat's recent messages are sent to your provider.
- Your music is shared with the assistant **only when a message asks about it** ("What song is playing?", "Explain these lyrics") or you
  press *Share song / Share lyrics*; the message shows what was shared. This can be switched off.

## Lyrics
Lyrics are fetched automatically from LRCLIB (https://lrclib.net) when a song starts; this sends the title, artist, album and
length, and can be turned off in Settings → Music & lyrics. If nothing is found you can load your own `.lrc` file from the
**Lyrics** tab (plain and enhanced per-word LRC are supported; remembered per track, and it takes priority over online lyrics).
Lyrics with word timing light up as they are sung. Lyrics that only have line timing light up a line at a time: VEX does not
invent word timing.

## Tests
```
npm test                        # interface logic, design tokens
cargo test -p vex-core -p vex   # everything behind the windows
python3 tests/run_ui.py         # real-browser checks of every window (python3 + playwright); add words to run some
```

## Layout
```
crates/vex-core/   pure Rust: settings, search, lyrics timing, AI requests, Lens, routines (no Windows needed to test)
crates/vex-link/   the encrypted phone link, shared with Android
src-tauri/         the Windows app: windows, tray, shortcuts, commands
src/               React windows: island, launcher, lens, hub, screenshot, connect, settings
src/styles/        design tokens and shared components
src/backend/       the interface to the app, and its stand-in for tests
android/           VEX Connect for Android (Kotlin, Compose)
docs/              architecture, plans, hardware test plan
```
