//! Writing the standard parts of a GeoPackage.

use crate::{crs::Crs, error::Error, geometry::{Shape, bounds}};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;

const APPLICATION_ID: i64 = 0x4750_4B47; // "GPKG"
/// Reference system id for definitions that have no EPSG code.
pub(crate) const CUSTOM_SRS: i32 = 100_000;

/// Opens a new database file and adds the tables every GeoPackage has.
pub(crate) fn create(path: &Path) -> Result<Connection, Error> {
    let db = Connection::open(path)?;
    db.execute_batch(&format!("PRAGMA application_id = {APPLICATION_ID}; PRAGMA user_version = 10300; PRAGMA foreign_keys = ON;"))?;
    db.execute_batch(include_str!("geopackage.sql"))?;
    Ok(db)
}

/// Creates the first map layer, with the extra columns given in SQL. Returns
/// the reference system id for its shapes.
pub(crate) fn add_layer(db: &Connection, table: &str, columns: &str, crs: Option<&Crs>, bounds: [f64; 4]) -> Result<i32, Error> {
    let mut systems = vec![Crs::from_epsg(4326)?];
    systems.extend(crs.cloned().filter(|c| c.epsg != Some(4326)));
    for crs in &systems {
        let (org, code) = crs.epsg.map_or(("NONE", CUSTOM_SRS), |code| ("EPSG", code));
        db.execute(
            "INSERT INTO gpkg_spatial_ref_sys VALUES (?1, ?2, ?3, ?2, ?4, NULL)",
            params![crs.wkt.split('"').nth(1).unwrap_or("unnamed"), code, org, crs.wkt],
        )?;
    }
    let srs = crs.map_or(-1, |c| c.epsg.unwrap_or(CUSTOM_SRS));
    let [min_x, min_y, max_x, max_y] = bounds;
    db.execute_batch(&format!(
        "CREATE TABLE {table} (fid INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, geom MULTIPOLYGON NOT NULL, {columns})"
    ))?;
    db.execute(
        "INSERT INTO gpkg_contents (table_name, data_type, identifier, min_x, min_y, max_x, max_y, srs_id)
         VALUES (?1, 'features', ?1, ?2, ?3, ?4, ?5, ?6)",
        params![table, min_x, min_y, max_x, max_y, srs],
    )?;
    db.execute("INSERT INTO gpkg_geometry_columns VALUES (?1, 'geom', 'MULTIPOLYGON', ?2, 0, 0)", params![table, srs])?;
    Ok(srs)
}

/// Adds a spatial index for `geom`, unless there is one, so that GIS programs
/// need not read every shape to draw a small part of the map. `shapes` belong
/// to the rows with `fid` 1, 2 and so on.
pub(crate) fn add_spatial_index<'a>(db: &Connection, table: &str, shapes: impl IntoIterator<Item = &'a Shape>) -> Result<(), Error> {
    let index = format!("rtree_{table}_geom");
    if db.query_row("SELECT 1 FROM sqlite_master WHERE name = ?1", [&index], |_| Ok(())).optional()?.is_some() {
        return Ok(());
    }
    db.execute_batch(&format!(
        "CREATE TABLE IF NOT EXISTS gpkg_extensions (
           table_name TEXT, column_name TEXT, extension_name TEXT NOT NULL, definition TEXT NOT NULL, scope TEXT NOT NULL,
           CONSTRAINT ge_tce UNIQUE (table_name, column_name, extension_name));
         CREATE VIRTUAL TABLE {index} USING rtree(id, minx, maxx, miny, maxy);"
    ))?;
    db.execute(
        "INSERT INTO gpkg_extensions VALUES (?1, 'geom', 'gpkg_rtree_index', 'http://www.geopackage.org/spec120/#extension_rtree', 'write-only')",
        [table],
    )?;
    let mut insert = db.prepare(&format!("INSERT INTO {index} VALUES (?1, ?2, ?3, ?4, ?5)"))?;
    for (fid, shape) in (1i64..).zip(shapes) {
        let [min_x, min_y, max_x, max_y] = bounds([shape]);
        if min_x <= max_x {
            insert.execute(params![fid, min_x, max_x, min_y, max_y])?;
        }
    }
    // These keep the index right when another program edits the map. They call
    // functions that such programs have and this one lacks. So, unlike in the
    // standard, the last two watch only `fid`: adding other fields must not
    // set them off.
    let there = "(NEW.geom NOTNULL AND NOT ST_IsEmpty(NEW.geom))";
    let gone = "(NEW.geom ISNULL OR ST_IsEmpty(NEW.geom))";
    let put = format!(
        "INSERT OR REPLACE INTO {index} VALUES (NEW.fid, ST_MinX(NEW.geom), ST_MaxX(NEW.geom), ST_MinY(NEW.geom), ST_MaxY(NEW.geom));"
    );
    let drop = format!("DELETE FROM {index} WHERE id");
    db.execute_batch(&format!(
        "CREATE TRIGGER {index}_insert AFTER INSERT ON {table} WHEN {there} BEGIN {put} END;
         CREATE TRIGGER {index}_update1 AFTER UPDATE OF geom ON {table} WHEN OLD.fid = NEW.fid AND {there} BEGIN {put} END;
         CREATE TRIGGER {index}_update2 AFTER UPDATE OF geom ON {table} WHEN OLD.fid = NEW.fid AND {gone} BEGIN {drop} = OLD.fid; END;
         CREATE TRIGGER {index}_update3 AFTER UPDATE OF fid ON {table} WHEN OLD.fid != NEW.fid AND {there} BEGIN {drop} = OLD.fid; {put} END;
         CREATE TRIGGER {index}_update4 AFTER UPDATE OF fid ON {table} WHEN OLD.fid != NEW.fid AND {gone} BEGIN {drop} IN (OLD.fid, NEW.fid); END;
         CREATE TRIGGER {index}_delete AFTER DELETE ON {table} WHEN OLD.geom NOTNULL BEGIN {drop} = OLD.fid; END;"
    ))?;
    Ok(())
}
