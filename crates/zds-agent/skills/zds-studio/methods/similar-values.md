# Goal: similar values

`kind: similar_values`, `field`, and `divide_by` the total. Areas in a zone get similar shares; zones then differ from each other.

- `divide_by: "none"` only for a field that is no count, such as a mean age or a price.
- `logarithm: true` if a few areas have very large values. The tool's advice says so.
- **Read**: `lowest_zone_per_100` and `highest_zone_per_100` are the rates of whole zones. `areas_inside_a_zone_more_alike_than_in_random_zones_percent`: 70 means that areas differ 70% less inside these zones than inside random ones. It says nothing about the gap between zones, and it is no proof of a pattern: only the test of find_number_of_zones is.
- Every area counts the same, whatever its population.
- **Few cases in each area**: use `similar-rates`.
- **Method**: sum of squares within zones, of standardised values.
