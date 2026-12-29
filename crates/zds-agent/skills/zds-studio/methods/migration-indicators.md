# Migration indicators

measure_migration, for areas or, with `run`, for zones.

**For each place** (`indicator`): Net migration = in − out. Net migration rate = the same for 100 people. Turnover rate = in + out for 100 people. Inflow, Outflow and their rates count one direction. Migration effectiveness = net ÷ turnover: 100 or −100 is all one way.

**For the whole map**: crude migration intensity, how many of 100 people moved between places; migration effectiveness index, how far moves change where people live, near 0 if they balance; aggregate net migration rate, both together; mean and median distance.

- Rates need the population of the year of the moves.
- Moves inside a place count only if the data have them.
- More places on the map always means more moves between places, so compare maps only with the same zones; see `migration-scales`.
- In the app the Migration panel shows the indicator you named. `save: true` writes CSV files, only if asked.
- **Sources**: Bell and others (2002); Rees and others (2017); Stillwell, Daras and Bell (2018).
