//! Adding a note from outside the Notes widget (the launcher's `note` command, automations).
//!
//! The widget's rules live in `src/hub/widgets/notes/logic.ts`; this file only knows the document's shape and limits,
//! and never drops anything it does not understand: the new note is inserted and everything else is kept as it was.

use serde_json::{json, Map, Value};

pub const KIND: &str = "notes";
pub const MAX_NOTES: usize = 60;
pub const MAX_BODY: usize = 8000;
pub const MAX_DOC_BYTES: usize = 400_000;

/// The document with one more note at the front, and that note's id.
pub fn add(doc: Value, text: &str, now_ms: u64) -> Result<(Value, String), String> {
    let body: String = text.trim().chars().filter(|c| !c.is_control() || *c == '\n' || *c == '\t').take(MAX_BODY).collect();
    if body.is_empty() {
        return Err("There is nothing to save in that note.".into());
    }
    let mut doc = match doc {
        Value::Object(m) => m,
        _ => Map::new(),
    };
    let mut notes = match doc.remove("notes") {
        Some(Value::Array(a)) => a,
        _ => Vec::new(),
    };
    if notes.len() >= MAX_NOTES {
        return Err(format!("You can keep up to {MAX_NOTES} notes. Delete one in the Hub to add another."));
    }
    let used = notes.iter().filter_map(number).max().unwrap_or(0);
    let next = doc.get("next").and_then(Value::as_u64).unwrap_or(1).max(used + 1);
    let id = format!("n{next}");
    notes.insert(0, json!({ "id": id, "body": body, "pinned": false, "createdAt": now_ms, "updatedAt": now_ms }));
    doc.insert("version".into(), json!(1));
    doc.insert("next".into(), json!(next + 1));
    doc.insert("notes".into(), Value::Array(notes));
    let doc = Value::Object(doc);
    if serde_json::to_vec(&doc).map_or(true, |v| v.len() > MAX_DOC_BYTES) {
        return Err("Notes storage is full. Delete a note in the Hub to add another.".into());
    }
    Ok((doc, id))
}

fn number(note: &Value) -> Option<u64> {
    note["id"].as_str()?.strip_prefix('n')?.parse().ok()
}

/// Keep notes the widget did not know about when it saves its whole document.
///
/// The widget holds the document in memory and saves all of it, so a note added here a moment earlier would be lost. A
/// stored note is unknown to the widget when its number is at or above the widget's own `next`, or when the widget has
/// since given that number to a different note (another creation time); that one is stored under a new number.
pub fn keep_unseen(stored: &Value, mut incoming: Value) -> Value {
    let Some(old) = stored["notes"].as_array() else { return incoming };
    let Some(mut next) = incoming["next"].as_u64() else { return incoming };
    let Some(new) = incoming["notes"].as_array() else { return incoming };
    let (known, first_unseen) = (new.clone(), next);
    let mut unseen = Vec::new();
    for note in old {
        // Only a note this app wrote itself: the widget has already repaired or dropped anything damaged.
        let Some(n) = number(note).filter(|_| note["body"].is_string() && note["createdAt"].is_u64()) else { continue };
        let twin = known.iter().find(|k| k["id"] == note["id"]);
        match twin {
            Some(k) if k["createdAt"] == note["createdAt"] => {}
            None if n < first_unseen => {} // the widget had it and deleted it
            _ => {
                let mut note = note.clone();
                let id = if twin.is_some() || n < next { next } else { n };
                note["id"] = json!(format!("n{id}"));
                next = id + 1;
                unseen.push(note);
            }
        }
    }
    if unseen.is_empty() {
        return incoming;
    }
    unseen.sort_by_key(|n| std::cmp::Reverse(number(n)));
    unseen.extend(known);
    unseen.truncate(MAX_NOTES);
    incoming["next"] = json!(next);
    incoming["notes"] = Value::Array(unseen);
    incoming
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: &str, body: &str, at: u64) -> Value {
        json!({"id": id, "body": body, "pinned": false, "createdAt": at, "updatedAt": at})
    }

    fn bodies(doc: &Value) -> Vec<(&str, &str)> {
        doc["notes"].as_array().unwrap().iter().map(|n| (n["id"].as_str().unwrap(), n["body"].as_str().unwrap())).collect()
    }

    #[test]
    fn a_widget_save_does_not_lose_a_note_added_behind_its_back() {
        let stored = json!({"next":4,"notes":[note("n3","from launcher",30), note("n2","b",20), note("n1","a",10)]});
        // The widget knew n1 and n2, edited n1 and deleted n2.
        let incoming = json!({"version":1,"next":3,"notes":[note("n1","a edited",10)]});
        let kept = keep_unseen(&stored, incoming);
        assert_eq!(bodies(&kept), vec![("n3", "from launcher"), ("n1", "a edited")]);
        assert_eq!(kept["next"], 4);
    }

    #[test]
    fn both_sides_using_the_same_number_keeps_both_notes() {
        let stored = json!({"next":3,"notes":[note("n2","from launcher",25), note("n1","a",10)]});
        let incoming = json!({"version":1,"next":3,"notes":[note("n2","typed in the Hub",26), note("n1","a",10)]});
        let kept = keep_unseen(&stored, incoming);
        assert_eq!(bodies(&kept), vec![("n3", "from launcher"), ("n2", "typed in the Hub"), ("n1", "a")]);
        assert_eq!(kept["next"], 4);
    }

    #[test]
    fn damaged_notes_the_widget_repaired_do_not_come_back() {
        let stored = json!({"next":"x","notes":[{"id":"n1","body":"fine"},{"id":"n1","body":"dup"},{"id":"bad","body":"no"},{"id":"n90","body":5,"createdAt":1},5,null]});
        let repaired = json!({"version":1,"next":3,"notes":[note("n2","another",9), note("n1","fine",0)]});
        assert_eq!(keep_unseen(&stored, repaired.clone()), repaired);
    }

    #[test]
    fn an_ordinary_save_is_untouched() {
        let stored = json!({"next":3,"notes":[note("n2","b",20), note("n1","a",10)]});
        let incoming = json!({"version":1,"next":3,"notes":[note("n1","a",10)]});
        assert_eq!(keep_unseen(&stored, incoming.clone()), incoming);
        assert_eq!(keep_unseen(&Value::Null, incoming.clone()), incoming);
        assert_eq!(keep_unseen(&stored, json!("odd")), json!("odd"));
    }

    #[test]
    fn the_first_note_creates_the_document_the_widget_expects() {
        let (doc, id) = add(Value::Null, "  buy groceries\nmilk ", 1000).unwrap();
        assert_eq!(id, "n1");
        assert_eq!(doc, json!({"version":1,"next":2,"notes":[{"id":"n1","body":"buy groceries\nmilk","pinned":false,"createdAt":1000,"updatedAt":1000}]}));
    }

    #[test]
    fn existing_notes_and_unknown_fields_are_kept_and_ids_never_repeat() {
        let doc = json!({"version":1,"next":3,"theme":"later","notes":[{"id":"n9","body":"old","pinned":true,"createdAt":1,"updatedAt":2,"colour":"x"}]});
        let (doc, id) = add(doc, "new", 5).unwrap();
        assert_eq!(id, "n10", "above both `next` and the highest id in use");
        assert_eq!(doc["next"], 11);
        assert_eq!(doc["theme"], "later");
        assert_eq!(doc["notes"][1]["colour"], "x");
        assert_eq!(doc["notes"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn limits_and_empty_text() {
        assert!(add(Value::Null, " \n\u{0} ", 1).is_err());
        let (doc, _) = add(Value::Null, &"é".repeat(MAX_BODY + 50), 1).unwrap();
        assert_eq!(doc["notes"][0]["body"].as_str().unwrap().chars().count(), MAX_BODY);
        let full = json!({"notes": vec![json!({"id":"n1","body":"x"}); MAX_NOTES]});
        assert!(add(full, "one more", 1).unwrap_err().contains("up to 60"));
        let heavy = json!({"notes": [{"id":"n1","body":"x".repeat(MAX_DOC_BYTES)}]});
        assert!(add(heavy, "one more", 1).unwrap_err().contains("full"));
    }
}
