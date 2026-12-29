# Rates of rare cases

Illness, deaths, accidents or other events that are few in each area, so that single areas mislead.

Always: `data`, `neighbours`, `similar-rates`, `zone-settings`, `number-of-zones`, `how-good`
If needed: `similar-values` if cases are many; `several-goals` with `equal-totals` if each zone needs enough people; `certain-borders`; `every-zoning` on small maps; `save-and-report`

## Ask
Which cases, and among whom. The number of zones can be found.

## Steps
1. Field: the count of cases. divide_by: the people who could be cases, of the same year.
2. find_number_of_zones also tests whether there is a pattern beyond chance. Do this even if the number is given, when the question is whether differences are real.
3. design_zones with similar_rates.
4. Look at the cases in each zone in `zone_list`. A zone with few cases, below about 20 as a rule of thumb, still has an uncertain rate: fewer zones or a higher `fewest_areas` helps.

## Judge and tell
- Tell the highest and lowest rate per 100, and the number of cases behind them.
- Say what the test with shuffled maps found, and that it is about the pattern as a whole and not about one zone.
- Zones were made to differ, so do not test their differences as if they had been drawn beforehand.

## Avoid
- Ranking the single areas by rate: the extremes are mostly the smallest ones.
- Saying why a rate is high. Age is a usual reason, and the data do not correct for it.
