# Goal: similar rates, allowing for chance

`kind: similar_rates`, `field` the cases, `divide_by` the population. With few cases, rates of single areas jump by luck. Here an area counts by how surprising its cases are, given the rate of its zone and its population, so small areas mislead less.

- **When**: deaths, rare illness, accidents. For common things, such as tenure, `similar-values` gives nearly the same and is easier to explain.
- **Read**: rates per 100 of whole zones, with the number of cases. `areas_inside_a_zone_more_alike_than_in_random_zones_percent`: 70 means that areas differ 70% less inside these zones than inside random ones. It says nothing about the gap between zones, and it is no proof of a pattern: only the test of find_number_of_zones is.
- `other_measure: true` judges by Pearson's chi-square and not by deviance. Use it only if asked. No number of zones is suggested with it.
- **Limit**: it allows for chance, not for age or other causes.
- **Source**: Poisson deviance; zones by statistical fit follow Daras (2005).
