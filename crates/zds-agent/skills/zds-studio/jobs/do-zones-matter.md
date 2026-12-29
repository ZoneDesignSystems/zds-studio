# Do the results depend on the zones?

Tests how far borders, statistics or migration figures would change with other zones.

Always: `data`, `neighbours`, `number-of-zones`, `certain-borders`, `every-zoning`, `migration-scales`
If needed: `equal-totals`, `similar-values`, `similar-rates` or `moves-inside` as the goal; `zone-settings`; `how-good`; `migration-indicators`; `distance-model`; `save-and-report`

## Ask
Which result is meant, only if it is not clear: the borders, a link between two variables, or migration.

## Steps
Choose by what may change:
- **Borders of a design**: check_borders with its run.
- **A better design**: `how-good`. On a map of up to 64 areas, study_zonings can prove the best.
- **A link between two variables**: study_zonings with x and y, both as shares. Up to 64 areas only. For several numbers of zones: `zones` the fewest and `up_to` the most, in one call.
- **Migration figures**: compare_scales.
- **A pattern on the map at all, or only chance**: find_number_of_zones, which compares with shuffled maps.
- A larger map and a link between two variables: make designs with two or three different numbers of zones, compare them, and say that this is only a few examples.

## Judge and tell
- Answer yes or no first, then the spread: from the 5th to the 95th percentile, and the value for the areas themselves.
- The best zoning is one of many and not typical. Never answer with its statistics alone.
- A wide spread means that a result from one set of zones should not be trusted alone.

## Avoid
- Offering to go through every zoning on a map of more than 64 areas.
- Calling a result wrong because it depends on zones. It holds for those zones.
