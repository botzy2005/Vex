//! What the launcher can do besides opening things: VEX actions, system controls and pages of Windows Settings.
//!
//! Everything is an entry in a fixed list and resolves to a [`Control`], a closed enum. Nothing typed ever becomes part of
//! a command: a settings page is looked up by its place in the list, and its address is written here.

use super::rank;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Control {
    Screenshot { mode: Shot },
    /// Look at a part of the screen with VEX Lens.
    Lens,
    Theme { theme: Look },
    ShowIsland,
    OpenHub,
    OpenWidget { widget: String },
    /// A page of VEX's own settings.
    VexPage { page: String },
    OpenConnect,
    Volume { percent: u8 },
    Mute { on: bool },
    PlayPause,
    Play,
    Pause,
    NextTrack,
    PreviousTrack,
    Lock,
    /// A page of Windows Settings, by its id in [`WINDOWS`].
    WindowsPage { id: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shot {
    Region,
    Screen,
    Window,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Look {
    Dark,
    Light,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Vex,
    System,
    Windows,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub title: String,
    pub subtitle: String,
    /// Other words for it, separated by `|`.
    pub words: &'static str,
    pub kind: Kind,
    pub control: Control,
}

/// (id, title, other words, address)
pub const WINDOWS: &[(&str, &str, &str, &str)] = &[
    ("display", "Display", "screen resolution|brightness|scale|monitor|night light", "ms-settings:display"),
    ("nightlight", "Night light", "blue light|warm colours", "ms-settings:nightlight"),
    ("sound", "Sound", "audio|speakers|output device|microphone input", "ms-settings:sound"),
    ("volume-mixer", "Volume mixer", "app volume", "ms-settings:apps-volume"),
    ("notifications", "Windows notifications", "alerts|do not disturb|focus assist", "ms-settings:notifications"),
    ("power", "Power and battery", "sleep|energy|battery saver|power mode", "ms-settings:powersleep"),
    ("storage", "Storage", "disk space|free up space|storage sense", "ms-settings:storagesense"),
    ("multitasking", "Multitasking", "snap windows|virtual desktops", "ms-settings:multitasking"),
    ("clipboard", "Windows clipboard", "clipboard sync", "ms-settings:clipboard"),
    ("about-pc", "About this PC", "device name|specs|windows version|ram|processor", "ms-settings:about"),
    ("bluetooth", "Bluetooth and devices", "pair headphones|connect device", "ms-settings:bluetooth"),
    ("printers", "Printers and scanners", "add printer", "ms-settings:printers"),
    ("mouse", "Mouse", "pointer speed|scroll", "ms-settings:mousetouchpad"),
    ("touchpad", "Touchpad", "gestures", "ms-settings:devices-touchpad"),
    ("wifi", "Wi-Fi", "wifi|wireless|internet|network connection", "ms-settings:network-wifi"),
    ("network", "Network and internet", "ethernet|ip address|connection status", "ms-settings:network-status"),
    ("vpn", "VPN", "virtual private network", "ms-settings:network-vpn"),
    ("hotspot", "Mobile hotspot", "share internet|tethering", "ms-settings:network-mobilehotspot"),
    ("proxy", "Proxy", "proxy server", "ms-settings:network-proxy"),
    ("airplane", "Airplane mode", "flight mode", "ms-settings:network-airplanemode"),
    ("background", "Desktop background", "wallpaper|desktop picture", "ms-settings:personalization-background"),
    ("colours", "Windows colours", "colors|windows dark mode|accent colour|transparency", "ms-settings:colors"),
    ("lockscreen", "Lock screen", "lock screen picture", "ms-settings:lockscreen"),
    ("taskbar", "Taskbar", "taskbar icons|task bar", "ms-settings:taskbar"),
    ("start", "Start menu", "start layout", "ms-settings:personalization-start"),
    ("fonts", "Fonts", "install font", "ms-settings:fonts"),
    ("apps", "Installed apps", "uninstall|remove program|apps and features|add or remove programs", "ms-settings:appsfeatures"),
    ("default-apps", "Default apps", "default browser|file associations|open with", "ms-settings:defaultapps"),
    ("startup-apps", "Startup apps", "start with windows|autostart|boot apps", "ms-settings:startupapps"),
    ("accounts", "Your account", "profile|microsoft account|user", "ms-settings:yourinfo"),
    ("signin", "Sign-in options", "password|pin|fingerprint|windows hello|face", "ms-settings:signinoptions"),
    ("date-time", "Date and time", "time zone|clock settings", "ms-settings:dateandtime"),
    ("language", "Language and region", "keyboard layout|add language", "ms-settings:regionlanguage"),
    ("typing", "Typing", "autocorrect|text suggestions", "ms-settings:typing"),
    ("game-mode", "Game mode", "gaming", "ms-settings:gaming-gamemode"),
    ("text-size", "Text size", "bigger text|make text bigger", "ms-settings:easeofaccess-display"),
    ("magnifier", "Magnifier", "zoom screen", "ms-settings:easeofaccess-magnifier"),
    ("contrast", "Contrast themes", "high contrast", "ms-settings:easeofaccess-highcontrast"),
    ("privacy", "Privacy and security", "permissions", "ms-settings:privacy"),
    ("camera", "Camera access", "webcam permission", "ms-settings:privacy-webcam"),
    ("microphone", "Microphone access", "mic permission", "ms-settings:privacy-microphone"),
    ("security", "Windows Security", "antivirus|defender|firewall|virus", "ms-settings:windowsdefender"),
    ("update", "Windows Update", "check for updates|updates", "ms-settings:windowsupdate"),
    ("recovery", "Recovery", "reset this pc|advanced startup", "ms-settings:recovery"),
    ("troubleshoot", "Troubleshoot", "fix problems|troubleshooter", "ms-settings:troubleshoot"),
    ("activation", "Activation", "product key|licence", "ms-settings:activation"),
];

/// The address of a page of Windows Settings.
pub fn windows_uri(id: &str) -> Option<&'static str> {
    WINDOWS.iter().find(|w| w.0 == id).map(|w| w.3)
}

const PAGES: &[(&str, &str, &str)] = &[
    ("appearance", "Appearance", "accent colour|look|presets|personalise vex"),
    ("island", "Island", "dynamic island settings|position|auto hide|size"),
    ("music", "Music and lyrics", "karaoke settings|lyrics settings"),
    ("assistant", "Assistant", "api key|ai settings|ai provider|ollama|openai|gemini|claude|model"),
    ("notifications", "Notifications", "notification settings"),
    ("clipboard", "Clipboard", "clipboard settings|clipboard history settings"),
    ("screenshot", "Screenshot", "screenshot settings|save folder"),
    ("lens", "Lens", "lens settings|visual search settings|cloud vision"),
    ("launcher", "Launcher", "search settings|search engine|index folders"),
    ("routines", "Routines", "automations|automation|workspaces|new routine"),
    ("connect", "Phone", "phone settings|android"),
    ("general", "General", "start vex with windows|introduction|welcome"),
    ("data", "Data and backup", "backup|back up vex|restore|export settings|import settings|vex data folder"),
    ("about", "About VEX", "version|vex version"),
];

pub fn is_vex_page(page: &str) -> bool {
    PAGES.iter().any(|p| p.0 == page)
}

/// Everything in the list, with the widgets the shell knows (`(kind, title)`).
pub fn entries(widgets: &[(String, String)]) -> Vec<Entry> {
    let e = |title: &str, subtitle: &str, words: &'static str, kind: Kind, control: Control| Entry { title: title.into(), subtitle: subtitle.into(), words, kind, control };
    let mut out = vec![
        e("Take a screenshot", "Choose part of the screen", "screenshot|screen shot|capture|snip|screenshot region|screen capture", Kind::Vex, Control::Screenshot { mode: Shot::Region }),
        e("Screenshot of the whole screen", "Captures at once", "full screenshot|full screen screenshot|screenshot entire screen|capture screen", Kind::Vex, Control::Screenshot { mode: Shot::Screen }),
        e("Screenshot of the active window", "Captures at once", "window screenshot|screenshot window|capture window", Kind::Vex, Control::Screenshot { mode: Shot::Window }),
        e("Look at the screen", "VEX Lens: read, translate, identify or explain a part of it", "lens|vex lens|google lens|visual search|scan qr code|qr code|copy text from screen|text from screen|ocr|what is on my screen|translate my screen|translate screen|identify|search with picture", Kind::Vex, Control::Lens),
        e("Dark theme", "Use dark VEX windows", "dark mode|night mode|dark", Kind::Vex, Control::Theme { theme: Look::Dark }),
        e("Light theme", "Use light VEX windows", "light mode|day mode|daylight|light", Kind::Vex, Control::Theme { theme: Look::Light }),
        e("Match the Windows theme", "Follow Windows", "system theme|auto theme|automatic theme", Kind::Vex, Control::Theme { theme: Look::System }),
        e("Show the island", "Bring the island back if it is hidden", "dynamic island|vex island|reveal island", Kind::Vex, Control::ShowIsland),
        e("Widgets Hub", "Open your widgets", "widgets|hub|dashboard", Kind::Vex, Control::OpenHub),
        e("VEX Connect", "Send files to and from your phone", "phone|send file to phone|pair phone|transfers|send to phone", Kind::Vex, Control::OpenConnect),
        e("Mute", "Turn the PC's sound off", "sound off|silence|mute sound|turn off sound", Kind::System, Control::Mute { on: true }),
        e("Unmute", "Turn the PC's sound on", "sound on|unmute sound|turn on sound", Kind::System, Control::Mute { on: false }),
        e("Play or pause", "Whatever is playing now", "play pause|toggle music", Kind::System, Control::PlayPause),
        e("Play", "Resume what was playing", "play music|resume|resume music|continue music", Kind::System, Control::Play),
        e("Pause", "Pause what is playing", "pause music|stop music|pause song|pause video", Kind::System, Control::Pause),
        e("Next track", "Skip this song", "next song|skip|skip song|skip track", Kind::System, Control::NextTrack),
        e("Previous track", "Back to the last song", "previous song|last song|back a song", Kind::System, Control::PreviousTrack),
        e("Lock this PC", "Ask for your password again", "lock|lock screen|lock computer|lock pc", Kind::System, Control::Lock),
    ];
    for (kind, title) in widgets {
        out.push(Entry { title: format!("{title} widget"), subtitle: "Open it in the Widgets Hub".into(), words: "", kind: Kind::Vex, control: Control::OpenWidget { widget: kind.clone() } });
    }
    for (page, title, words) in PAGES {
        out.push(e(&format!("VEX settings: {title}"), "Open this page of VEX settings", words, Kind::Vex, Control::VexPage { page: (*page).into() }));
    }
    for (id, title, words, _) in WINDOWS {
        out.push(e(title, "Windows Settings", words, Kind::Windows, Control::WindowsPage { id: (*id).into() }));
    }
    out
}

/// Words people put around what they want ("switch to dark mode, please").
const FILLER: &[&str] = &[
    "a", "an", "the", "my", "me", "to", "please", "switch", "change", "turn", "set", "go", "take", "make", "show", "open", "launch", "into", "use", "enable", "activate", "get", "do", "this", "it", "of", "for", "can", "could",
    "you", "i", "want",
];

/// The words that matter, or the text itself when nothing else is left.
fn essence(q: &str) -> String {
    let kept: Vec<&str> = q.split_whitespace().filter(|w| !FILLER.contains(&w.to_lowercase().as_str())).collect();
    if kept.is_empty() {
        q.to_string()
    } else {
        kept.join(" ")
    }
}

/// How well the typed text means this entry. Another word for it counts a little less than its name.
pub fn score(q: &str, e: &Entry) -> Option<u32> {
    let short = essence(q);
    let one = |text: &str, name: &str| rank::score(text, name);
    let names = [one(q, &e.title), if short == q { None } else { one(&short, &e.title) }].into_iter().flatten().max();
    // A loose match on a synonym is noise: all the typed words must be in one.
    let words = e.words.split('|').filter(|w| !w.is_empty()).flat_map(|w| [one(q, w), one(&short, w)]).flatten().filter(|s| *s >= 380).map(|s| s - 40).max();
    names.into_iter().chain(words).max()
}

/// "volume 30", "set the volume to 30%", "volume to 30 percent".
pub fn volume(q: &str) -> Option<u8> {
    let t = q.to_lowercase();
    let words: Vec<&str> = t.split_whitespace().filter(|w| !FILLER.contains(w) && !matches!(*w, "percent" | "%" | "at" | "sound")).collect();
    match words[..] {
        ["volume", n] | [n, "volume"] => n.trim_end_matches('%').parse::<u8>().ok().filter(|n| *n <= 100),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn best(q: &str) -> Control {
        let list = entries(&[("countdown".into(), "Countdown".into()), ("procs".into(), "Running apps".into())]);
        let mut v: Vec<_> = list.into_iter().filter_map(|e| score(q, &e).map(|s| (s, e))).collect();
        v.sort_by_key(|x| std::cmp::Reverse(x.0));
        v.into_iter().next().unwrap_or_else(|| panic!("nothing for {q}")).1.control
    }

    #[test]
    fn plain_sentences_find_the_right_action() {
        for (q, want) in [
            ("take a screenshot", Control::Screenshot { mode: Shot::Region }),
            ("switch to dark mode", Control::Theme { theme: Look::Dark }),
            ("scan a qr code", Control::Lens),
            ("what is on my screen", Control::Lens),
            ("light mode", Control::Theme { theme: Look::Light }),
            ("turn off the sound", Control::Mute { on: true }),
            ("pause the music", Control::Pause),
            ("skip this song", Control::NextTrack),
            ("lock my pc", Control::Lock),
            ("countdown widget", Control::OpenWidget { widget: "countdown".into() }),
            ("wifi", Control::WindowsPage { id: "wifi".into() }),
            ("bluetooth", Control::WindowsPage { id: "bluetooth".into() }),
            ("change my wallpaper", Control::WindowsPage { id: "background".into() }),
            ("check for updates", Control::WindowsPage { id: "update".into() }),
            ("api key", Control::VexPage { page: "assistant".into() }),
            ("automations", Control::VexPage { page: "routines".into() }),
        ] {
            assert_eq!(best(q), want, "{q}");
        }
    }

    #[test]
    fn volume_takes_a_number() {
        for (q, want) in [("volume 30", Some(30)), ("set the volume to 45%", Some(45)), ("set volume to 0 percent", Some(0)), ("volume 101", None), ("volume", None), ("volume up please now", None)] {
            assert_eq!(volume(q), want, "{q}");
        }
    }

    #[test]
    fn the_lists_are_sound() {
        let mut ids = std::collections::HashSet::new();
        for (id, title, _, uri) in WINDOWS {
            assert!(ids.insert(*id), "{id} twice");
            assert!(!title.is_empty() && uri.starts_with("ms-settings:") && uri.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '-')), "{uri}");
        }
        assert_eq!(windows_uri("wifi"), Some("ms-settings:network-wifi"));
        assert_eq!(windows_uri("ms-settings:evil"), None);
        assert!(is_vex_page("launcher") && !is_vex_page("../x"));
    }
}
