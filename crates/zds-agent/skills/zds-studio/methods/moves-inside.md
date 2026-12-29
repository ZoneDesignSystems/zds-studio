# Goal: moves kept inside

`kind: keep_moves_inside`, `field` the name of the moves. Zones are drawn so that people who move stay in the same zone, more than chance would give.

- **Read**: `moves_inside_percent` beside `expected_by_chance_percent`. 50 against 10 is strong, 50 against 45 is nothing.
- `other_measure: true` does not take off chance. One zone then takes nearly everything, so use it only with a goal of equal totals.
- **Uneven sizes are normal.** If they matter, add equal totals; see `several-goals`.
- **Too many zones**: those beyond what the moves support become as small as allowed. `fewest_areas` or equal totals prevents it.
- **Source**: modularity of a directed network (Leicht and Newman 2008; Farmer and Fotheringham 2011).
