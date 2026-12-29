# How certain borders are

check_borders compares the best design with others that are at most 5% worse, or the `percent` you give.

- **Read**: certain borders are in at least 90% of good designs, doubtful ones in less than half. Mostly doubtful means: the zones reach the goal, but could be drawn in many other ways, so do not read meaning into single borders.
- `average_certainty_of_the_borders_of_each_zone` is about the borders of a zone. It is not the share of designs in which the zone exists.
- **Usual**: equal totals give fewer certain borders, since many divisions are equally even. Clear patterns in similar values give more. In a trial with 8 zones of Leeds it was 8% against 47%.
- **Exact** with a `study` that visited all zonings; for a run they are estimates, and on large maps they look more certain than they are.
- On the map: *Show how certain borders are* in the Runs panel, and *Save borders…* there.
- It says nothing about errors in the data.
- **Method**: counting for a study; a Metropolis sampler for a run.
