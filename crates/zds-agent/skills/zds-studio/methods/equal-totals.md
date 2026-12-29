# Goal: equal totals

`kind: equal_totals`, `field`: a count. The gaps of all zones from the mean are squared and added up, so large gaps count for more.

- **Read**: smallest, mean and largest zone, and `furthest_from_mean_percent`.
- **Uneven result?** Look for the cause in this order: compactness too high, another goal with too much weight, too few starts, zones so small that a single area is a large part of them.
- `other_measure: true` adds plain gaps, not squared. Total error is then smaller, but single zones may be far off.
- **Limit**: areas are never cut. With few areas in a zone, even the best is uneven.
- **Source**: search in the spirit of Openshaw's automated zoning procedure (1977).
