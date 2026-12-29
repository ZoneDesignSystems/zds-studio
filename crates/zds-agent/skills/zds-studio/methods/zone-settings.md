# Settings: shapes, sizes and starts

- `compactness`: 0 ignores shape. 0.1 to 0.3 gives tidier zones at a small cost; 0.1 is a good start. 1 weighs shape as much as all goals together, so use it only if the person puts shape first. In a trial with 12 equal zones of Leeds, the furthest zone was 0.3% from the mean at 0, 4 to 6% at 0.1 to 0.3, and 12% at 1.
- `fewest_areas`: 3 keeps out tiny zones of one or two odd areas. Raise it if zones are too small to be useful; 1 sets no limit.
- `starts`: random beginnings, 50 if left out. More starts can only improve the result. On maps over 2,000 areas 20 is enough to begin with; for a final design use 200 or more.
- What you leave out is taken from the Design panel. Do not change what the person set there without saying so.
- **By hand only**: *Use graphics card*, the seed, and turning off the improvement of the best starts, all under *More settings*.
- **Method**: random and merged beginnings, moves of single areas, simulated annealing (Kirkpatrick and others 1983), and exact solutions of small groups of zones.
