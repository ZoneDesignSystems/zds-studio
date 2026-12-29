# Every possible zoning of a small map

study_zonings goes through all zonings, or a fair random sample if there are too many. **Up to 64 areas only.** Results depend on the zones used: the modifiable areal unit problem, with a scale effect (number of zones) and a zoning effect (where borders run).

- **Needs a goal** even if the question is about a statistic. Use equal_totals of the population, and `size` the same field.
- **Link of two variables**: `x` and `y` with their totals in `x_divide_by` and `y_divide_by`.
- **Several numbers of zones**: `zones` the fewest and `up_to` the most.
- **Read** `spread_over_zonings`: `pearson` from `percentile_5` to `percentile_95`, its `median`, and `areas_themselves`. Compare medians between numbers of zones for the scale effect, and look at the width for the zoning effect.
- `best_zoning` holds the statistics of one zoning, the best for the goal. It is not typical.
- `best_is_proven`: only then may you say that no better one exists.
- **Source**: Openshaw and Taylor (1979).
