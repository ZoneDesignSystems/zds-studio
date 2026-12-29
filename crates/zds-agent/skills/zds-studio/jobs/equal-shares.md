# Zones with equal shares of people, work or money

Territories for teams, practices, schools, budgets or votes.

Always: `data`, `neighbours`, `equal-totals`, `zone-settings`, `how-good`
If needed: `number-of-zones`; `several-goals` with `similar-values`, `similar-rates` or `moves-inside`; `certain-borders`; `every-zoning` to prove the best on a small map; `save-and-report`

## Ask
What must be equal, and how many zones or how much each can take. Ask only for what is missing.

## Steps
1. The field is what makes the work: older people for care, pupils for schools, everyone for votes.
2. A size and not a number is given: zones = total of the field ÷ size, rounded. No search is needed.
3. design_zones with one goal, equal_totals. If people must travel in the zone, compactness 0.1; that is enough, and compact shapes need no goal of their own.
4. Look at `furthest_from_mean_percent`. Over 10: lower the compactness or raise `starts`, and design again before you answer. With a second goal beside it, give equal_totals 4 times the weight instead.
5. The size is a limit that no zone may pass: some zones always lie above the mean, so design again with a few more zones, about 5%, until the largest is below it.

## Judge and tell
- Tell the smallest and the largest zone, and how far the furthest is from the mean.
- Up to about 5% is even for most uses, and over 10% is not: then say so. These are rules of thumb; the person decides.
- If size was given, compare the largest zone with it.

## Avoid
- Percentages as the field. Totals need counts.
- Compactness near 1: it weighs as much as the goal, and zones become unequal.
- Equal people is not equal work or equal travel. Say so if the person speaks of either.
