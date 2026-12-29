//! Core engine for automated zone design: building a contiguity graph from
//! areal units, grouping those units into contiguous zones that optimise an
//! objective, and keeping the data, settings and results in a project file.

pub mod borders;
mod certainty;
mod codes;
pub mod contiguity;
pub mod crs;
pub mod display;
mod dissolve;
pub mod error;
mod exact;
pub mod excel;
pub mod explore;
mod export;
pub mod flows;
mod geojson;
pub mod geometry;
mod geopackage;
#[cfg_attr(target_family = "wasm", path = "no_gpu.rs")]
mod gpu;
pub mod indicators;
pub mod interaction;
mod minimum;
pub mod graph;
pub mod layer;
pub mod links;
pub mod migration;
pub mod objective;
pub mod partition;
pub mod project;
pub mod scales;
pub mod search;
pub mod share;
pub mod size;
pub mod spec;
pub mod study;
mod study_store;
pub mod table;
pub mod zonings;

pub use borders::Borders;
pub use codes::Codes;
pub use contiguity::{Rule, build_graph, link_islands};
pub use crs::Crs;
pub use dissolve::dissolve;
pub use error::Error;
pub use explore::{Curve, Evidence, Measure, Point, Range, Suggestion, explore, suggest};
pub use gpu::graphics_card;
pub use graph::Graph;
pub use layer::{Layer, Only, ReadOptions, fingerprint};
pub use objective::Objective;
pub use partition::Partition;
pub use project::{Content, Fields, Project, SourceState, Variety};
pub use search::{Control, Outcome, Settings, design, design_with};
pub use certainty::{Certainty, MOST_PERCENT};
pub use study::{Question, Study, Variable, count_zonings, study};
pub use study_store::StudySummary;
pub use spec::{Advice, Aim, ContiguitySpec, Criterion, Spec, advise};
