//! A code for each zoning, by which the same zoning found twice is recognised.
//!
//! The code says which areas are together and nothing else, so the numbers of
//! the zones and the order in which they were made do not matter. It is made as
//! in Zobrist hashing: each area has a random-looking number, a zone's code
//! mixes the XOR of its areas' numbers, and a zoning's code adds up its zones'.
//! When an area moves, only two zones' codes change.

use sha2::{Digest, Sha256};

/// The numbers of a map's areas. They come from the area ids, so that the same
/// zones get the same code in every run, project and version.
pub struct Codes(Vec<u128>);

impl Codes {
    pub fn new(ids: &[String]) -> Self {
        let number = |id: &String| {
            let hash = Sha256::digest(id.as_bytes());
            u128::from_le_bytes(hash[..16].try_into().expect("16 bytes"))
        };
        Self(ids.iter().map(number).collect())
    }

    /// The code of a zoning with zone labels `0..zones`.
    pub fn zoning(&self, zone_of: &[u32], zones: usize) -> u128 {
        let mut mixed = vec![0; zones];
        for (&zone, number) in zone_of.iter().zip(&self.0) {
            mixed[zone as usize] ^= number;
        }
        mixed.into_iter().map(scramble).fold(0, u128::wrapping_add)
    }
}

/// Mixes the bits so that adding codes says something about whole zones. Without
/// it, moving an area could change two zones by amounts that cancel out. No two
/// inputs give the same output: both kinds of step can be undone.
fn scramble(mut code: u128) -> u128 {
    for factor in [0x9E37_79B9_7F4A_7C15_F39C_C060_5CED_C835, 0xC2B2_AE3D_27D4_EB4F_1656_67B1_9E37_79F9] {
        code ^= code >> 67;
        code = code.wrapping_mul(factor);
    }
    code ^ code >> 67
}

/// For each code, the position of the first equal one, unless it is itself first.
pub fn repeats<T: Eq + std::hash::Hash>(codes: &[T]) -> Vec<Option<usize>> {
    let mut first = std::collections::HashMap::new();
    let earlier = codes.iter().enumerate().map(|(i, code)| Some(*first.entry(code).or_insert(i)).filter(|&f| f != i));
    earlier.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// Every way to divide the areas, contiguous or not, in order of labels.
    fn every_division(areas: usize) -> Vec<Vec<u32>> {
        let mut all = vec![vec![]];
        for _ in 0..areas {
            all = all
                .into_iter()
                .flat_map(|labels: Vec<u32>| {
                    let next = labels.iter().max().map_or(0, |m| m + 1);
                    (0..=next).map(move |z| [&labels[..], &[z]].concat())
                })
                .collect();
        }
        all
    }

    #[test]
    fn different_zonings_have_different_codes() {
        let ids: Vec<String> = (1..=10).map(|i| i.to_string()).collect();
        let codes = Codes::new(&ids);
        let all = every_division(ids.len());
        // The Bell number for 10.
        assert_eq!(all.len(), 115_975);
        let mut seen = HashMap::new();
        // Also when only 64 of the bits are compared.
        let mut halves = [const { Vec::new() }; 2];
        for labels in &all {
            let code = codes.zoning(labels, 10);
            assert_eq!(seen.insert(code, labels), None);
            halves[0].push(code as u64);
            halves[1].push((code >> 64) as u64);
        }
        for mut half in halves {
            half.sort_unstable();
            half.dedup();
            assert_eq!(half.len(), all.len());
        }
    }

    #[test]
    fn zone_numbers_and_area_order_do_not_matter() {
        let ids = ["a", "b", "c", "d", "e"].map(String::from);
        let code = Codes::new(&ids).zoning(&[0, 0, 1, 2, 1], 3);
        assert_eq!(code, Codes::new(&ids).zoning(&[2, 2, 0, 1, 0], 3));
        let turned = ["e", "d", "c", "b", "a"].map(String::from);
        assert_eq!(code, Codes::new(&turned).zoning(&[1, 2, 1, 0, 0], 3));
        assert_ne!(code, Codes::new(&ids).zoning(&[0, 0, 1, 1, 2], 3));
        // Codes are stored in projects, so they must never change.
        assert_eq!(format!("{code:032x}"), "486449ae9b42bcfd7df416200956cf45");
    }

    #[test]
    fn repeats_point_to_the_first() {
        assert_eq!(repeats(&[5, 6, 5, 7, 6, 5]), [None, None, Some(0), None, Some(1), Some(0)]);
    }
}
