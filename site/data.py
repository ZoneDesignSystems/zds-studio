"""Makes site/data.json, the numbers and the map of the presentation page, with the engine and the two demos.
Usage: python site/data.py <empty folder for working files>. Needs numpy, mapshaper and target/release/zds."""
import csv
import json
import shutil
import sqlite3
import subprocess
import sys
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np

ROOT, WORK = Path(__file__).resolve().parents[1], Path(sys.argv[1])
UK, ENGLAND = ROOT / "demo/UK_Districts", ROOT / "demo/England_LSOA21"
ZONES = [4, 6, 8, 12, 16, 24, 32, 40]
WORK.mkdir(parents=True, exist_ok=True)


def zds(*words): subprocess.run([ROOT / "target/release/zds", "project", *map(str, words)], check=True, stdout=subprocess.DEVNULL)


def uk():
    project = WORK / "uk.gpkg"
    zds("new", project, "--map", UK / "UK_Districts.shp", "--id", "CODE", "--all-fields")
    zds("flows", project, UK / "Flows.csv", "--name", 2010, "--origin", "origin", "--destination", "destination", "--movers", "MOVERS2010", "--zero-negatives")
    found, run = {}, 0
    for way, goal in (("equal", ("--equal", "POP2010")), ("moves", ("--keep-moves", 2010))):
        for zones in ZONES:
            run += 1
            zds("run", project, "--name", f"{way}{zones}", "--link-islands", "-z", zones, *goal, "--compactness", 0.1, "--runs", 100)
            zds("export", project, "--run", run, "-o", WORK / "zoning.csv")
            found[way, zones] = read(WORK / "zoning.csv")
    for at, zones in enumerate(ZONES, 1):
        zds("scales", project, "--flows", 2010, "--link-islands", "--from", zones, "--to", zones, "--zonings", 50)
        zds("scale-zoning", project, at, zones, 1, "-o", WORK / "zoning.csv")
        found["random", zones] = read(WORK / "zoning.csv")

    shell = shutil.which("mapshaper")
    subprocess.run([shell, UK / "UK_Districts.shp", "-simplify", "1.2%", "keep-shapes", "-filter-islands", "min-area=4km2", "-filter-fields", "CODE,NAME",
                    "-o", WORK / "uk.json", "format=topojson", "quantization=2500", "bbox"], check=True, stderr=subprocess.DEVNULL)
    shape = json.loads((WORK / "uk.json").read_text("utf8"))
    areas = next(iter(shape["objects"].values()))["geometries"]
    codes = [a["properties"]["CODE"] for a in areas]
    with sqlite3.connect(project) as db: people = dict(db.execute("SELECT area_id, POP2010 FROM areas"))
    with open(UK / "Flows.csv", encoding="utf-8-sig") as f:
        moves = [(r["origin"], r["destination"], max(0, float(r["MOVERS2010"]))) for r in csv.DictReader(f) if r["origin"] != r["destination"]]

    all_moves = sum(m for *_, m in moves)

    def rings(a): return [a["arcs"]] if a["type"] == "Polygon" else a["arcs"]
    users = defaultdict(set)
    for at, a in enumerate(areas):
        for polygon in rings(a):
            for ring in polygon:
                for arc in ring: users[arc if arc >= 0 else ~arc].add(at)

    ways, before = {}, None
    for way in ("equal", "moves", "random"):
        ways[way] = []
        for at, zones in enumerate(ZONES):
            zoning = found[way, zones]
            zone = [zoning[c] - 1 for c in codes]
            colours = paint(zone, zones, users, ways[way][-1] if at else before)
            total = Counter()
            for c in people: total[zoning[c]] += people[c]
            kept = sum(m for a, b, m in moves if zoning[a] == zoning[b]) / all_moves
            left, came = Counter(), Counter()
            for a, b, m in moves: left[zoning[a]] += m; came[zoning[b]] += m
            chance = sum(left[z] * came[z] for z in left) / all_moves ** 2
            ways[way].append({"zone": zone, "colour": colours, "gap": round(max(total.values()) / min(total.values()), 2), "kept": round(100 * kept, 1), "chance": round(100 * chance, 1)})
        before = ways[way][0]
    west, south, east, north = shape["bbox"]
    return {"size": {"width": round(east - west), "height": round(north - south)}, "zones": ZONES, "names": [a["properties"]["NAME"] for a in areas], "areas": [rings(a) for a in areas], "arcs": shape["arcs"], "ways": ways}


def read(file):
    with open(file, encoding="utf-8-sig") as f: return {r["AreaID"]: int(r["ZoneID"]) for r in csv.DictReader(f)}


def paint(zone, zones, users, before):
    """Neighbours get different colours, and areas keep their colour from the picture before where they can."""
    near = defaultdict(set)
    for pair in users.values():
        z = {zone[a] for a in pair}
        for a in z: near[a] |= z - {a}
    same = defaultdict(Counter)
    if before:
        for a, z in enumerate(zone): same[z][before["colour"][before["zone"][a]]] += 1
    colours = [None] * zones
    # The zone with the fewest colours left goes first.
    while None in colours:
        z = max((z for z in range(zones) if colours[z] is None), key=lambda z: (len({colours[n] for n in near[z]} - {None}), len(near[z])))
        free = [c for c in range(6) if c not in {colours[n] for n in near[z]}]
        used = Counter(colours)
        colours[z] = max(free, key=lambda c: (same[z][c], -used[c]))
    return colours


def england():
    """Correlation of two shares over the areas, and over 20 sets of zones of each size made for equal population."""
    project, sizes = WORK / "england.gpkg", [3000, 1000, 300, 100, 30, 10]
    zds("new", project, "--map", ENGLAND / "England_LSOA21.shp", "--id", "LSOA21CD", "--fields", "POP_TOTAL,DISABLED,N_UNEMP,N_ACTIVE")
    for zones in sizes:
        zds("run", project, "--name", zones, "--link-islands", "-z", zones, "--equal", "POP_TOTAL", "--compactness", 0.1, "--runs", 20, "--no-annealing", "--no-exact-groups")
    db = sqlite3.connect(project)
    fid, *_ = zip(*(rows := db.execute("SELECT fid, DISABLED, POP_TOTAL, N_UNEMP, N_ACTIVE FROM areas ORDER BY fid").fetchall()))
    counts, place = np.array(rows, float)[:, 1:], {f: i for i, f in enumerate(fid)}
    def r(m): return round(float(np.corrcoef(m[:, 0] / m[:, 1], m[:, 2] / m[:, 3])[0, 1]), 3)
    out = [{"zones": len(rows), "r": [r(counts)]}]
    for run, zones in enumerate(sizes, 1):
        values = []
        for rank in range(1, 21):
            z = np.array(db.execute("SELECT area, zone FROM zds_zoning WHERE run_id = ? AND rank = ?", (run, rank)).fetchall())
            m = np.zeros((zones, 4))
            np.add.at(m, z[:, 1] - 1, counts[[place[a] for a in z[:, 0]]])
            values.append(r(m))
        out.append({"zones": zones, "r": sorted(values)})
    return out


with ThreadPoolExecutor() as both:
    parts = both.submit(uk), both.submit(england)
data = {"uk": parts[0].result(), "england": parts[1].result()}
(ROOT / "site/data.json").write_text(json.dumps(data, ensure_ascii=False, separators=(",", ":")), "utf8", newline="\n")
for way, all in data["uk"]["ways"].items(): print(way, [(n, w["gap"], w["kept"], w["chance"]) for n, w in zip(ZONES, all)])
for row in data["england"]: print(row["zones"], row["r"][0], np.median(row["r"]).round(3), row["r"][-1], sum(v < 0 for v in row["r"]), "below 0")
