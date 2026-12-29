# Distance model

measure_migration with `distance_model`. How moves fall with distance, given how many leave and reach each place.

- `power` is usual between regions, `exponential` for short distances.
- **Beta** is the strength: the larger, the shorter the moves. With power, doubling the distance divides moves by 2 to the power of beta: beta 1.5 leaves about a third, beta 2 a quarter.
- `r_squared`: how well the model reproduces the flows. `misplaced_movers_percent`: movers who would have to change origin or destination to match it.
- Compare beta only with the same kind of decay, the same areas and the same way to find it.
- `most_likely_beta: true` takes the statistically most likely value; left out, the model has the true mean distance, as in ASPIC. Say which.
- `model_inside: true` only if the flows have moves inside places.
- Up to 4,000 places. It describes, and does not say why people move.
- **Sources**: Wilson (1970); Stillwell (1983), ASPIC.
