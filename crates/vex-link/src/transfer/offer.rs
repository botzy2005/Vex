//! Validation of what the other device says it wants to send. Nothing in an offer is trusted.

use super::names::sanitize_name;
use crate::error::LinkError;
use serde::{Deserialize, Serialize};

pub const MAX_FILES: usize = 100;
pub const MAX_FILE_SIZE: u64 = 20 * 1024 * 1024 * 1024;
/// Largest total in one offer. Keeps arithmetic far from overflow and refuses absurd offers early.
pub const MAX_TOTAL_SIZE: u64 = 200 * 1024 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferFile {
    pub idx: u32,
    pub name: String,
    pub size: u64,
    /// Last-modified time of the source file in Unix milliseconds. Resuming is only allowed when it is present and equal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<u64>,
}

/// Which side sends: the phone uses odd transfer ids, the PC even ones.
pub fn id_belongs_to_phone(id: u32) -> bool {
    id % 2 == 1
}

/// Check an incoming offer and return it with clean names. `from_phone` says which side sent it.
pub fn validate_offer(id: u32, files: &[OfferFile], from_phone: bool) -> Result<Vec<OfferFile>, LinkError> {
    if id == 0 || id_belongs_to_phone(id) != from_phone {
        return Err(LinkError::Malformed);
    }
    if files.is_empty() || files.len() > MAX_FILES {
        return Err(LinkError::Malformed);
    }
    let mut total: u64 = 0;
    let mut out = Vec::with_capacity(files.len());
    for (i, f) in files.iter().enumerate() {
        if f.idx as usize != i || f.size > MAX_FILE_SIZE || f.name.len() > 4096 {
            return Err(LinkError::Malformed);
        }
        total = total.checked_add(f.size).ok_or(LinkError::Malformed)?;
        if total > MAX_TOTAL_SIZE {
            return Err(LinkError::Malformed);
        }
        out.push(OfferFile { idx: f.idx, name: sanitize_name(&f.name), size: f.size, modified: f.modified });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(idx: u32, name: &str, size: u64) -> OfferFile {
        OfferFile { idx, name: name.into(), size, modified: Some(5) }
    }

    #[test]
    fn a_normal_offer_is_accepted_and_names_are_cleaned() {
        let v = validate_offer(1, &[f(0, "../a.txt", 10), f(1, "CON", 0)], true).unwrap();
        assert_eq!(v[0].name, "a.txt");
        assert_eq!(v[1].name, "_CON");
        assert_eq!(v[1].size, 0, "empty files are allowed");
    }

    #[test]
    fn ids_must_match_the_side_that_sends() {
        assert!(validate_offer(1, &[f(0, "a", 1)], true).is_ok());
        assert!(validate_offer(2, &[f(0, "a", 1)], false).is_ok());
        assert!(validate_offer(2, &[f(0, "a", 1)], true).is_err(), "the phone may not use an even id");
        assert!(validate_offer(1, &[f(0, "a", 1)], false).is_err());
        assert!(validate_offer(0, &[f(0, "a", 1)], false).is_err());
    }

    #[test]
    fn invalid_metadata_is_refused() {
        assert!(validate_offer(1, &[], true).is_err());
        assert!(validate_offer(1, &(0..=MAX_FILES as u32).map(|i| f(i, "a", 1)).collect::<Vec<_>>(), true).is_err());
        assert!(validate_offer(1, &[f(1, "a", 1)], true).is_err(), "indices start at 0");
        assert!(validate_offer(1, &[f(0, "a", 1), f(0, "b", 1)], true).is_err(), "indices are unique");
        assert!(validate_offer(1, &[f(0, "a", MAX_FILE_SIZE + 1)], true).is_err());
        assert!(validate_offer(1, &[f(0, "a", u64::MAX)], true).is_err());
        assert!(validate_offer(1, &[f(0, "a", MAX_FILE_SIZE), f(1, "b", u64::MAX)], true).is_err(), "no overflow");
        let many: Vec<_> = (0..11).map(|i| f(i, "x", MAX_FILE_SIZE)).collect();
        assert!(validate_offer(1, &many, true).is_err(), "total limit");
        assert!(validate_offer(1, &[f(0, &"n".repeat(5000), 1)], true).is_err());
    }
}
