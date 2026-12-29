//! Writes the known coordinate systems as a table. The library has them in one
//! function so large that browsers run out of memory over it.

use std::{env, fmt::Write, fs, path::Path};

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let mut table = String::from("&[\n");
    for code in 0..=u16::MAX {
        if let Some(d) = crs_definitions::from_code(code) {
            writeln!(table, "Definition {{ code: {code}, wkt: {:?}, proj4: {:?} }},", d.wkt, d.proj4).expect("text can grow");
        }
    }
    table.push(']');
    let folder = env::var("OUT_DIR").expect("set by cargo");
    fs::write(Path::new(&folder).join("definitions.rs"), table).expect("the build folder can be written");
}
