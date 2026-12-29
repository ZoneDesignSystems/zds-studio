use zds_core::{Crs, Layer, display::display};

fn at(points: &[[f64; 2]], crs: Option<Crs>) -> Layer {
    let ring = points.iter().chain(&points[..1]).copied().collect();
    Layer { ids: vec!["1".into()], shapes: vec![vec![vec![ring]]], columns: vec![], crs, flows: vec![] }
}

/// Expected values come from PROJ (pyproj), using the same datum shifts.
#[test]
fn projected_maps_land_in_the_right_place() {
    let places = [
        (27700, [530000.0, 180000.0], [-0.128354, 51.503991]),
        (2100, [476000.0, 4204000.0], [23.728400, 37.985923]),
        (3857, [-250000.0, 6700000.0], [-2.245788, 51.442818]),
        (32634, [740000.0, 4200000.0], [23.730198, 37.915906]),
        (3035, [3600000.0, 3200000.0], [-0.411660, 51.446941]),
        (4326, [23.7, 37.9], [23.700000, 37.900000]),
    ];
    for (epsg, [x, y], [lon, lat]) in places {
        let layer = at(&[[x, y], [x + 1.0, y], [x, y + 1.0]], Some(Crs::from_epsg(epsg).unwrap()));
        let shown = display(&layer).unwrap();
        assert!(shown.located);
        // 0.0001 degrees is roughly ten metres.
        assert!((shown.bounds[0] - lon).abs() < 1e-4 && (shown.bounds[1] - lat).abs() < 1e-4, "{epsg}: {:?}", shown.bounds);
        serde_json::from_str::<serde_json::Value>(&shown.geojson).unwrap();
    }
}

#[test]
fn maps_without_a_known_system_are_still_drawn() {
    let shown = display(&at(&[[5e5, 5e5], [6e5, 5e5], [6e5, 6e5]], None)).unwrap();
    assert!(!shown.located);
    assert!(shown.bounds.iter().all(|v| v.abs() <= 1.0 + 1e-9));
}

#[test]
fn coordinates_that_contradict_the_system_are_refused() {
    let layer = at(&[[5e5, 5e5], [6e5, 5e5], [6e5, 6e5]], Some(Crs::from_epsg(4326).unwrap()));
    assert!(display(&layer).is_err());
}
