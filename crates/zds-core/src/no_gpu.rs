//! Stands in for `gpu.rs` in a browser, where searches run on the CPU only.

use crate::{error::{Error, input}, graph::Graph};

pub(crate) struct Table;

impl Table {
    pub fn new(_: &[[f64; 2]], _: bool) -> Self {
        Self
    }
}

#[allow(dead_code)]
pub(crate) struct Start {
    pub zones: usize,
    pub stop: usize,
    pub salt: u32,
    pub goal: f64,
    pub border: f64,
}

/// Can never exist, so its methods can never be called.
pub(crate) enum Batches {}

impl Batches {
    pub fn capacity(&self) -> usize {
        match *self {}
    }

    pub fn batch(&self, _: &Table, _: &[Start]) -> &Self {
        match *self {}
    }

    pub fn load<'z>(&self, _: &Table, _: impl Iterator<Item = (&'z [u32], usize)>) {
        match *self {}
    }

    pub fn merge(&self, _: impl Fn() -> bool) {
        match *self {}
    }

    pub fn improve(&self, _: usize, _: impl Fn() -> bool) -> Vec<bool> {
        match *self {}
    }

    pub fn zone_of(&self) -> Vec<u32> {
        match *self {}
    }
}

pub(crate) fn with_batches<T>(_: &Graph, _: impl FnOnce(&mut Batches) -> Result<T, Error>) -> Result<T, Error> {
    input("the graphics card cannot be used in a browser")
}

pub fn graphics_card() -> Option<String> {
    None
}
