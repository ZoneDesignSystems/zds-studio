//! Roughly how much results add to a project file. The figures were measured on
//! maps of 20 to 33,755 areas and came within about a tenth of the real growth.

use crate::study::most_kept;

/// Bytes that a run with this many starts adds.
pub fn run_bytes(areas: usize, starts: usize) -> u64 {
    starts as u64 * (760 + 15 * areas as u64)
}

/// Bytes that a study adds, given how many zonings there are, or `None` if they
/// cannot be counted.
pub fn study_bytes(areas: usize, count: Option<u128>) -> u64 {
    study_with(areas, count.map_or(1, most_kept))
}

/// The most that a study can add, whatever the number of zonings.
pub fn largest_study_bytes(areas: usize) -> u64 {
    study_with(areas, crate::study::MOST_KEPT)
}

fn study_with(areas: usize, kept: u64) -> u64 {
    110_000 + kept * (155 + 21 * areas as u64)
}
