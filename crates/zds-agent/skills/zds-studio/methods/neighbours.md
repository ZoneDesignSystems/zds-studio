# Neighbours: which areas may be together

A zone is always in one piece: its areas touch.

- **Usual**: areas are neighbours if they share a border. `corners_touch` also counts those that meet at one point. It is rarely needed and gives odd shapes.
- **Islands**: `link_islands` joins them to the nearest area. Without links an island cannot join any zone.
- **Bridges, tunnels, ferries and rivers**: no tool can change single links, and `corners_touch` does not help. The person does it: *Edit links on the map* under Neighbours in the Design panel, then click one area and the other. The same removes a link, for example across a river without a bridge. The links are kept in the project, and later designs use them.
- A link only allows two areas to be in one zone. It does not force them.
