# Migration at different numbers of zones

compare_scales makes many random zonings for each number of zones and measures migration in each.

- **Read** `mean` for the scale effect, and `least` to `most` for the effect of where borders run.
- Intensity rises with the number of zones, since more moves then cross a border. Fewer and larger zones show less migration, though the same people moved.
- `slope_against_log10_of_zones` lets maps with different numbers of zones be compared.
- `runs`: compares all results of your own runs with different numbers of zones. These were made for a goal and are not typical.
- `distance_model` fits beta to every zoning, and is much slower.
- On larger maps some zonings are more likely than others; the answer says so.
- **Sources**: Rees and others (2017); Stillwell, Daras and Bell (2018).
