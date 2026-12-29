# Zones of areas that are alike

Shows where something is common or rare: health, disability, deprivation, students, work.

Always: `data`, `neighbours`, `similar-values`, `zone-settings`, `number-of-zones`, `how-good`
If needed: `similar-rates` if cases are few in each area; `several-goals` if zones must also be of similar size; `equal-totals`; `certain-borders`; `every-zoning` on small maps; `save-and-report`

## Ask
Only the topic and the place, if they are missing. The number of zones can be found.

## Steps
1. Take the count and the total it is part of, from the same dataset and year.
2. No number of zones given: find_number_of_zones, then design with its suggestion. Given: use it.
3. design_zones with similar_values, `field` the count, `divide_by` the total. This one goal is enough. Add equal totals only if the person wants zones of similar size, since it blurs the pattern.
4. For names of places, show_zones of the highest and lowest zone with name_field.

## Judge and tell
- Answer the question itself: which zone or part is highest and lowest, with both rates.
- Zones that differ much from each other are the success. How even their populations are does not matter here.
- If the starts do not agree, as usual on large maps, say that borders could run a little differently.

## Avoid
- Counts without a total: areas with more people have more of everything.
- Saying that everyone in a zone is alike. Areas are alike on average, people are not.
