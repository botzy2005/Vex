//! File names from another device are untrusted. Both ends sanitise independently, so a malicious peer cannot choose a
//! path, hide an extension, or name a Windows device.

/// Longest name kept, in UTF-8 bytes. Leaves room for " (99)" and the `.vexpart` suffix inside a 255-byte file-system limit.
pub const MAX_NAME_BYTES: usize = 180;
/// Longest extension kept when a long name is shortened.
const MAX_EXT_BYTES: usize = 16;
pub const FALLBACK_NAME: &str = "file";

fn is_hidden_format_char(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}' | '\u{061C}' | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}'
    )
}

fn is_reserved_stem(stem: &str) -> bool {
    let s = stem.trim_end_matches([' ', '.']).to_ascii_uppercase();
    matches!(s.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$")
        || ((s.starts_with("COM") || s.starts_with("LPT")) && s.chars().count() == 4 && {
            let last = s.chars().last().unwrap();
            last.is_ascii_digit() || matches!(last, '\u{00B9}' | '\u{00B2}' | '\u{00B3}')
        })
}

/// Cut `s` to at most `max` bytes without splitting a character.
fn truncate_bytes(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// A safe single-segment file name. Never empty, never a path, never reserved on Windows.
pub fn sanitize_name(raw: &str) -> String {
    // 1. Only the last path segment, whichever separator the other platform used.
    let last = raw.rsplit(['/', '\\']).next().unwrap_or("");
    // 2. Drop control and invisible formatting characters; replace characters Windows forbids.
    let mut s: String = last
        .chars()
        .filter(|c| !c.is_control() && !is_hidden_format_char(*c))
        .map(|c| if matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') { '_' } else { c })
        .collect();
    // 3. No leading/trailing spaces, no trailing dots (Windows silently strips them, which changes the name).
    s = s.trim_matches(' ').trim_end_matches(['.', ' ']).to_string();
    if s.is_empty() || s == "." || s == ".." {
        return FALLBACK_NAME.to_string();
    }
    // 4. Reserved device names, with or without an extension ("con.txt" is still the console).
    let stem = s.split('.').next().unwrap_or("");
    if is_reserved_stem(stem) {
        s.insert(0, '_');
    }
    // 5. Length, keeping a short extension.
    if s.len() > MAX_NAME_BYTES {
        let shortened = {
            let (stem, ext) = match s.rfind('.') {
                Some(i) if i > 0 && s.len() - i <= MAX_EXT_BYTES => (&s[..i], &s[i..]),
                _ => (s.as_str(), ""),
            };
            let kept = truncate_bytes(stem, MAX_NAME_BYTES - ext.len()).trim_end_matches(['.', ' ']);
            if kept.is_empty() { format!("{FALLBACK_NAME}{ext}") } else { format!("{kept}{ext}") }
        };
        s = shortened;
    }
    s
}

/// `name`, or `name (1)`, `name (2)`... (before the extension) until `taken` says the name is free.
pub fn unique_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(name) {
        return name.to_string();
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    for n in 1..100_000u32 {
        let candidate = format!("{stem} ({n}){ext}");
        if !taken(&candidate) {
            return candidate;
        }
    }
    // Practically unreachable; keeps the function total.
    format!("{stem} (copy){ext}")
}

/// Eight hex characters that identify "this file from this device" so an interrupted transfer can find its partial file again.
/// The modified time is part of the key: a changed source file never resumes a stale partial.
/// `occurrence` is 0 for the first file with this name, size and time in an offer, 1 for the second, and so on: two
/// photos with identical metadata must not share one partial file. It is mixed in only when above 0, so keys of ordinary
/// files do not change.
pub fn partial_key(device_id: &str, name: &str, size: u64, modified: Option<u64>, occurrence: u32) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(b"VEXLINK/1/partial");
    h.update(device_id.as_bytes());
    h.update([0]);
    h.update(name.as_bytes());
    h.update([0]);
    h.update(size.to_be_bytes());
    h.update(modified.unwrap_or(0).to_be_bytes());
    if occurrence > 0 {
        h.update(b"twin");
        h.update(occurrence.to_be_bytes());
    }
    h.finalize()[..4].iter().map(|b| format!("{b:02x}")).collect()
}

/// Name of the temporary file a download is written to until it is verified: `<name>.<key>.vexpart`.
pub fn partial_file_name(name: &str, key: &str) -> String {
    format!("{name}.{key}.vexpart")
}

/// True for a file name this program creates for partial downloads (used for cleaning up old ones, nothing else).
pub fn is_partial_file_name(name: &str) -> bool {
    let Some(rest) = name.strip_suffix(".vexpart") else { return false };
    let Some((_, key)) = rest.rsplit_once('.') else { return false };
    key.len() == 8 && key.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_tricks_keep_only_the_last_segment() {
        for (raw, want) in [
            ("../../Windows/System32/evil.dll", "evil.dll"),
            ("..\\..\\evil.exe", "evil.exe"),
            ("/etc/passwd", "passwd"),
            ("C:\\Users\\me\\a.txt", "a.txt"),
            ("C:a.txt", "C_a.txt"),
            ("a/b\\c/d.txt", "d.txt"),
            ("photos/", FALLBACK_NAME),
            ("..", FALLBACK_NAME),
            (".", FALLBACK_NAME),
            ("", FALLBACK_NAME),
            ("   ", FALLBACK_NAME),
        ] {
            assert_eq!(sanitize_name(raw), want, "{raw:?}");
        }
    }

    #[test]
    fn forbidden_and_invisible_characters_are_removed() {
        assert_eq!(sanitize_name("a<b>c:d\"e|f?g*h.txt"), "a_b_c_d_e_f_g_h.txt");
        assert_eq!(sanitize_name("a\u{0}b\u{7}c\n.txt"), "abc.txt");
        // Right-to-left override: "photo\u{202E}gpj.exe" would display as "photoexe.jpg".
        assert_eq!(sanitize_name("photo\u{202E}gpj.exe"), "photogpj.exe");
        assert_eq!(sanitize_name("re\u{200B}port\u{FEFF}.pdf"), "report.pdf");
    }

    #[test]
    fn windows_quirks_are_neutralised() {
        // Trailing dots/spaces are stripped by Windows, which would change the name and hide an extension.
        assert_eq!(sanitize_name("report.txt. . "), "report.txt");
        assert_eq!(sanitize_name(" lead.txt"), "lead.txt");
        // Alternate data streams use a colon.
        assert_eq!(sanitize_name("a.txt:evil.exe"), "a.txt_evil.exe");
        for reserved in ["CON", "prn.txt", "Aux", "NUL.tar.gz", "COM1", "lpt9.log", "com\u{00B9}", "CONIN$", "con ."] {
            let s = sanitize_name(reserved);
            assert!(s.starts_with('_'), "{reserved:?} -> {s:?}");
        }
        for fine in ["console.txt", "COM10", "LPT", "comma.txt", "nulled"] {
            assert_eq!(sanitize_name(fine), fine);
        }
    }

    #[test]
    fn long_names_are_shortened_but_keep_a_short_extension() {
        let s = sanitize_name(&format!("{}.mp4", "a".repeat(400)));
        assert!(s.len() <= MAX_NAME_BYTES && s.ends_with(".mp4"));
        let s = sanitize_name(&"é".repeat(300));
        assert!(s.len() <= MAX_NAME_BYTES);
        assert!(s.chars().all(|c| c == 'é'), "no character is split");
        let s = sanitize_name(&format!("x.{}", "e".repeat(300)));
        assert!(s.len() <= MAX_NAME_BYTES);
        assert!(!s.is_empty());
    }

    #[test]
    fn ordinary_names_pass_through_unchanged() {
        for n in ["holiday photo (1).jpg", "naïve résumé.docx", "日本語.txt", ".gitignore", "a.b.c.tar.gz", "名前 – copy.png"] {
            assert_eq!(sanitize_name(n), n);
        }
    }

    #[test]
    fn sanitizing_twice_changes_nothing() {
        for raw in ["../x.txt", "CON", "a:b", "x\u{202E}y.exe", &"b".repeat(300), "  .. ", "a.txt. ."] {
            let once = sanitize_name(raw);
            assert_eq!(sanitize_name(&once), once, "{raw:?}");
        }
    }

    #[test]
    fn unique_names_never_collide() {
        let taken = |n: &str| ["a.txt", "a (1).txt", "noext", "noext (1)", ".hidden"].contains(&n);
        assert_eq!(unique_name("fresh.txt", taken), "fresh.txt");
        assert_eq!(unique_name("a.txt", taken), "a (2).txt");
        assert_eq!(unique_name("noext", taken), "noext (2)");
        assert_eq!(unique_name(".hidden", taken), ".hidden (1)");
        assert_eq!(unique_name("archive.tar.gz", |n| n == "archive.tar.gz"), "archive.tar (1).gz");
    }

    #[test]
    fn partial_files_are_named_by_device_file_size_and_modified_time() {
        let k = partial_key("dev", "a.mp4", 10, Some(5), 0);
        assert_eq!(k.len(), 8);
        assert_eq!(k, partial_key("dev", "a.mp4", 10, Some(5), 0), "stable");
        let twin1 = partial_key("dev", "a.mp4", 10, Some(5), 1);
        assert_ne!(k, twin1, "the second identical file gets its own partial");
        assert_ne!(twin1, partial_key("dev", "a.mp4", 10, Some(5), 2));
        for other in [partial_key("dev2", "a.mp4", 10, Some(5), 0), partial_key("dev", "b.mp4", 10, Some(5), 0), partial_key("dev", "a.mp4", 11, Some(5), 0), partial_key("dev", "a.mp4", 10, Some(6), 0)] {
            assert_ne!(k, other);
        }
        let n = partial_file_name("a.mp4", &k);
        assert!(is_partial_file_name(&n));
        assert!(!is_partial_file_name("a.mp4"));
        assert!(!is_partial_file_name("notes.vexpart"));
        assert!(!is_partial_file_name("a.ZZZZZZZZ.vexpart"));
        assert!(!is_partial_file_name("a.ABCDEF12.vexpart"), "only the lower-case keys this program writes");
        assert!(n.len() <= 255 && partial_file_name(&"é".repeat(90), &k).len() <= 255);
    }
}
