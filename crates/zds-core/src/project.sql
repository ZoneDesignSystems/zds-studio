-- Zone design tables. Areas are referred to by their fid in the areas table.
CREATE TABLE zds_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE zds_source (
  id INTEGER PRIMARY KEY, kind TEXT NOT NULL CHECK (kind IN ('map', 'csv')), path TEXT NOT NULL,
  sha256 TEXT NOT NULL, key_field TEXT,
  imported_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')));
CREATE TABLE zds_field (
  name TEXT PRIMARY KEY COLLATE NOCASE, source_id INTEGER NOT NULL REFERENCES zds_source(id),
  source_name TEXT NOT NULL);
CREATE TABLE zds_contiguity (id INTEGER PRIMARY KEY, settings TEXT NOT NULL UNIQUE);
CREATE TABLE zds_contiguity_edge (
  contiguity_id INTEGER NOT NULL REFERENCES zds_contiguity(id), area_a INTEGER NOT NULL, area_b INTEGER NOT NULL,
  border_length REAL NOT NULL, is_link INTEGER NOT NULL,
  PRIMARY KEY (contiguity_id, area_a, area_b)) WITHOUT ROWID;
CREATE TABLE zds_scenario (
  id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, settings TEXT NOT NULL,
  updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')));
-- A run keeps its own copy of the settings, so editing a scenario never
-- changes what is recorded about results already obtained.
CREATE TABLE zds_run (
  id INTEGER PRIMARY KEY, scenario_id INTEGER NOT NULL REFERENCES zds_scenario(id), settings TEXT NOT NULL,
  contiguity_id INTEGER NOT NULL REFERENCES zds_contiguity(id), app_version TEXT NOT NULL, seconds REAL NOT NULL,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')));
CREATE TABLE zds_solution (
  run_id INTEGER NOT NULL REFERENCES zds_run(id), rank INTEGER NOT NULL, start INTEGER NOT NULL,
  score REAL NOT NULL, border_length REAL NOT NULL, combined REAL NOT NULL, moves INTEGER NOT NULL,
  converged INTEGER NOT NULL, PRIMARY KEY (run_id, rank)) WITHOUT ROWID;
CREATE TABLE zds_zoning (
  run_id INTEGER NOT NULL, rank INTEGER NOT NULL, area INTEGER NOT NULL, zone INTEGER NOT NULL,
  PRIMARY KEY (run_id, rank, area),
  FOREIGN KEY (run_id, rank) REFERENCES zds_solution(run_id, rank)) WITHOUT ROWID;
