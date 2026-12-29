# Places that gain and lose people

Rankings of places by moves in and out, how much people move, and how far.

Always: `data`, `migration-indicators`
If needed: `distance-model` for how far people move; `moves-inside` and `neighbours` for zones of moves; `migration-scales` for the effect of scale; `save-and-report`

## Ask
The year, if there are several and none is named.

## Steps
1. describe_project: which moves and which populations there are. Use the population of the year of the moves.
2. measure_migration, always with `indicator`. Who gains or loses, or in and out set against each other: Net migration (people) or Net migration rate (for the size of the place). How busy a place is, whether it gains or loses: Turnover rate, which adds those who come and those who leave. It never answers who lost or gained. Leaving only: Outflow rate.
3. Between zones of a design: give `run` as well.

## Judge and tell
- Name the place, the number, its unit and the year.
- Give people and rate if they point to different places: large cities lead in people, small places in rates.
- Net migration near 0 can hide many moves both ways. Turnover shows them.

## Avoid
- Outflow alone as an answer to who lost people. Most who leave are replaced.
- Reasons for moving, ages or origins that the data do not hold. The moves are not split by age.
- Births, deaths and moves from abroad are not in it, so it is not the change of the population.
