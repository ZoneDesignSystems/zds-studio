//! Links between areas edited by hand: kept in the project, and passed on as files.

use crate::{
    error::{Error, input},
    graph::Graph,
    layer::Layer,
    project::{Project, json, parse},
    spec::{ContiguitySpec, LinkEdits, Links},
    table::read_csv,
};
use rusqlite::OptionalExtension;
use std::{collections::{HashMap, HashSet}, path::Path};

/// How a pair of areas came to be neighbours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkKind {
    Border,
    Island,
    ByHand,
}

/// Every pair of neighbours in a graph, with its border length and kind.
pub fn listed_links(graph: &Graph, links: &Links, edits: &LinkEdits, layer: &Layer) -> Vec<(u32, u32, f64, LinkKind)> {
    let by_hand: HashSet<(&str, &str)> = edits.linked.iter().flat_map(|(a, b)| [(a.as_str(), b.as_str()), (b, a)]).collect();
    let links: HashSet<(u32, u32)> = links.iter().copied().collect();
    let kind = |a: u32, b: u32| match links.contains(&(a, b)) {
        false => LinkKind::Border,
        true if by_hand.contains(&(&layer.ids[a as usize][..], &layer.ids[b as usize][..])) => LinkKind::ByHand,
        true => LinkKind::Island,
    };
    graph.edges().map(|(a, b, border)| (a, b, border, kind(a, b))).collect()
}

impl Project {
    /// The links edited by hand that new designs should use.
    pub fn link_edits(&self) -> Result<LinkEdits, Error> {
        let saved: Option<String> = self.db.query_row("SELECT value FROM zds_meta WHERE key = 'link_edits'", [], |r| r.get(0)).optional()?;
        saved.map_or_else(|| Ok(LinkEdits::default()), |s| parse(&s))
    }

    pub fn save_link_edits(&mut self, edits: &LinkEdits) -> Result<(), Error> {
        self.db.execute("INSERT OR REPLACE INTO zds_meta VALUES ('link_edits', ?1)", [json(edits)])?;
        Ok(())
    }

    /// Links two areas or removes the link between them, whatever made it.
    /// Returns the edits that do so and saves them for new designs.
    pub fn edit_link(&mut self, spec: &ContiguitySpec, layer: &Layer, (a, b): (u32, u32), link: bool) -> Result<LinkEdits, Error> {
        if a == b || a.max(b) as usize >= layer.len() {
            return input("a link needs two different areas of the map");
        }
        let (a, b) = (a.min(b), a.max(b));
        let pair = (layer.ids[a as usize].clone(), layer.ids[b as usize].clone());
        let mut spec = spec.clone();
        let turned = (pair.1.clone(), pair.0.clone());
        for list in [&mut spec.edits.linked, &mut spec.edits.unlinked] {
            list.retain(|p| *p != pair && *p != turned);
        }
        // Taking back an earlier edit is often enough.
        if self.graph(&spec, layer)?.0.has_edge(a, b) != link {
            let list = if link { &mut spec.edits.linked } else { &mut spec.edits.unlinked };
            list.push(pair);
            // The same edits in another order are then the same settings.
            list.sort();
        }
        self.save_link_edits(&spec.edits)?;
        Ok(spec.edits)
    }

    /// Saves the whole graph as a CSV table with a row for each pair of neighbours.
    pub fn export_links(&mut self, spec: &ContiguitySpec, layer: &Layer, path: &Path) -> Result<(), Error> {
        self.check_not_a_source(path)?;
        let (graph, links) = self.graph(spec, layer)?;
        let bad = |e: csv::Error| Error::Input(format!("the links could not be saved: {e}"));
        let mut table = csv::Writer::from_writer(Vec::new());
        table.write_record(["AreaID", "NeighbourID", "BorderLength", "Kind"]).map_err(bad)?;
        for (a, b, border, kind) in listed_links(&graph, &links, &spec.edits, layer) {
            let kind = match kind {
                LinkKind::Border => "border",
                LinkKind::Island => "island",
                LinkKind::ByHand => "by hand",
            };
            table.write_record([&layer.ids[a as usize], &layer.ids[b as usize], &border.to_string(), kind]).map_err(bad)?;
        }
        let text = table.into_inner().expect("memory can be written to");
        Ok(std::fs::write(path, text)?)
    }

    /// Reads a CSV table whose first two columns hold every pair of neighbours,
    /// and finds the edits that give this map just those links. Any others that
    /// the map has are removed. Returns the edits and saves them for new designs.
    pub fn import_links(&mut self, spec: &ContiguitySpec, layer: &Layer, path: &Path) -> Result<LinkEdits, Error> {
        let table = read_csv(path)?;
        let [from, to, ..] = &table[..] else { return input("the file needs two columns with the ids of linked areas") };
        let place: HashMap<&str, u32> = (0..).zip(&layer.ids).map(|(i, id)| (id.as_str(), i)).collect();
        let (mut wanted, mut unknown) = (HashSet::new(), Vec::new());
        for (a, b) in from.values.iter().zip(&to.values) {
            let (a, b) = match (a.text(), b.text()) {
                (None, None) => continue,
                (a, b) => (a.unwrap_or_default(), b.unwrap_or_default()),
            };
            match (place.get(&a[..]), place.get(&b[..])) {
                (Some(&a), Some(&b)) if a != b => {
                    wanted.insert((a.min(b), a.max(b)));
                }
                (Some(_), Some(_)) => {}
                (None, _) => unknown.push(a),
                (_, None) => unknown.push(b),
            }
        }
        if let Some(first) = unknown.first() {
            return input(format!("{} rows name areas that are not on this map, such as \"{first}\"; nothing was changed", unknown.len()));
        }
        if wanted.is_empty() {
            return input("the file has no links; nothing was changed");
        }
        let names = |pairs: HashSet<(u32, u32)>| {
            let mut named: Vec<_> = pairs.into_iter().map(|(a, b)| (layer.ids[a as usize].clone(), layer.ids[b as usize].clone())).collect();
            named.sort();
            named
        };
        // Links by hand can make automatic ones to islands go away, so look
        // again until none is missing. Every round adds some, so this ends.
        let (mut spec, mut linked) = (ContiguitySpec { edits: LinkEdits::default(), ..spec.clone() }, HashSet::new());
        let extra = loop {
            let there: HashSet<(u32, u32)> = self.graph(&spec, layer)?.0.edges().map(|(a, b, _)| (a, b)).collect();
            let missing: Vec<_> = wanted.difference(&there).copied().collect();
            if missing.is_empty() {
                break there.difference(&wanted).copied().collect();
            }
            linked.extend(missing);
            spec.edits.linked = names(linked.clone());
        };
        spec.edits.unlinked = names(extra);
        self.save_link_edits(&spec.edits)?;
        Ok(spec.edits)
    }
}
