//! Portable names and no-replace publication; Linux recovery of a CLOSED
//! library's SQLite rollback journal remains disabled until verified.
use crate::Error;
use std::path::Path;
pub(crate) fn valid_destination_name(name: &str) -> bool {
    if name.is_empty()
        || name.len() > 255
        || name.eq_ignore_ascii_case("CONIN$")
        || name.eq_ignore_ascii_case("CONOUT$")
        || name.ends_with([' ', '.'])
        || name.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*'])
        || name.bytes().any(|b| b < b' ')
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    let port = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"));
    !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        && !port.is_some_and(|n| {
            matches!(
                n,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
}
pub(crate) fn publish(stage: &Path, destination: &Path) -> Result<(), Error> {
    Ok(refshelf_platform_linux::publish_noreplace(
        stage,
        destination,
    )?)
}
