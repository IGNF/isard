//! The services' contract (`tests/fixtures/services.json`): each request made to the Géoplateforme and to an OGC API
//! service, answered from the servers' recorded answers, and what is read of them. The SDK's test
//! (`packages/typescript/test/services/services.test.ts`) reads the same cases; `geocode` was written by main's
//! TypeScript before the port.

use isard_services::catalog::{ogc_api, wmts};
use isard_services::elevation::Elevation;
use isard_services::geocoding::{GeocodedPlace, Geocoder, PlaceKind, ReverseGeocoder};
use isard_services::geoplateforme::Geoplateforme;
use isard_services::routing::{
    IsochroneCost, IsochroneDirection, IsochroneQuery, RouteOptimization, RouteQuery, Router, TravelProfile,
};
use isard_system::{Fetch, FetchError, Request};
use serde_json::Value;
use std::cell::RefCell;
use std::path::PathBuf;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../tests/fixtures")
}

fn fixture() -> Value {
    serde_json::from_slice(&std::fs::read(fixtures().join("services.json")).unwrap()).unwrap()
}

/// The recorded answers by URL, the URLs asked kept in order
struct Recorded {
    fixture: Value,
    asked: RefCell<Vec<String>>,
}

impl Fetch for Recorded {
    type Body = Vec<u8>;

    async fn fetch(&self, request: &Request) -> Result<Option<Vec<u8>>, FetchError> {
        let url = &request.url;

        self.asked.borrow_mut().push(url.clone());
        if let Some(file) = self.fixture["answers"][url].as_str() {
            return Ok(Some(std::fs::read(fixtures().join("services").join(file)).unwrap()));
        }
        if self.fixture["missing"].as_array().unwrap().iter().any(|m| m == url) {
            return Ok(None);
        }
        panic!("not recorded: {url}");
    }
}

/// A future that never waits (the answers are files) run to its end
fn run<T>(future: impl Future<Output = T>) -> T {
    let mut future = pin!(future);

    match future.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("a recorded answer does not wait"),
    }
}

fn service() -> Geoplateforme<Recorded> {
    Geoplateforme::new(Recorded {
        fixture: fixture(),
        asked: RefCell::default(),
    })
}

/// The URLs the service asked
fn asked(service: &Geoplateforme<Recorded>) -> Vec<String> {
    service.fetch().asked.take()
}

fn pair(value: &Value) -> [f64; 2] {
    [value[0].as_f64().unwrap(), value[1].as_f64().unwrap()]
}

fn places(value: &Value) -> Vec<GeocodedPlace> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|p| GeocodedPlace {
            label: p["label"].as_str().unwrap().to_owned(),
            lon_lat: pair(&p["lonLat"]),
            kind: match p["kind"].as_str().unwrap() {
                "address" => PlaceKind::Address,
                "place" => PlaceKind::Place,
                _ => PlaceKind::Coordinates,
            },
        })
        .collect()
}

fn count(value: &Value) -> u32 {
    u32::try_from(value.as_u64().unwrap()).unwrap()
}

#[test]
fn geocoding_as_main_typescript_read_it() {
    for case in fixture()["geocode"].as_array().unwrap() {
        let service = service();
        let found = run(service.geocode(case["text"].as_str().unwrap(), count(&case["count"]))).unwrap();
        let url: Vec<String> = case["url"].as_str().map(str::to_owned).into_iter().collect();

        assert_eq!(found, places(&case["places"]), "{}", case["text"]);
        assert_eq!(asked(&service), url);
    }
}

#[test]
fn reverse_geocoding() {
    for case in fixture()["reverse"].as_array().unwrap() {
        let service = service();
        let found = run(service.reverse(pair(&case["lonLat"]), count(&case["count"]))).unwrap();

        assert_eq!(found, places(&case["places"]));
        assert_eq!(asked(&service), [case["url"].as_str().unwrap()]);
    }
}

#[test]
fn routes_and_none_where_there_is_no_road() {
    for case in fixture()["route"].as_array().unwrap() {
        let service = service();
        let query = RouteQuery {
            start: pair(&case["start"]),
            end: pair(&case["end"]),
            profile: if case["profile"] == "car" {
                TravelProfile::Car
            } else {
                TravelProfile::Pedestrian
            },
            optimization: if case["optimization"] == "fastest" {
                RouteOptimization::Fastest
            } else {
                RouteOptimization::Shortest
            },
        };
        let route = run(service.route(&query)).unwrap();

        assert_eq!(asked(&service), [case["url"].as_str().unwrap()]);
        if case["none"] == true {
            assert_eq!(route, None);
            continue;
        }

        let route = route.unwrap();

        assert_eq!(route.distance, case["distance"].as_f64().unwrap());
        assert_eq!(route.duration, case["duration"].as_f64().unwrap());
        assert_eq!(
            route.path.len(),
            usize::try_from(case["points"].as_u64().unwrap()).unwrap()
        );
        assert_eq!(route.path[0], pair(&case["first"]));
        assert_eq!(route.path[route.path.len() - 1], pair(&case["last"]));

        let bounds: Vec<f64> = case["bounds"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect();

        assert_eq!(route.bounds[..], bounds[..]);
    }
}

#[test]
fn isochrones() {
    for case in fixture()["isochrone"].as_array().unwrap() {
        let service = service();
        let query = IsochroneQuery {
            point: pair(&case["point"]),
            profile: TravelProfile::Car,
            cost: IsochroneCost::Time,
            value: case["value"].as_f64().unwrap(),
            direction: IsochroneDirection::Departure,
        };
        let area = run(service.isochrone(&query)).unwrap().unwrap();
        let rings: Vec<u64> = case["rings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap())
            .collect();

        assert_eq!(asked(&service), [case["url"].as_str().unwrap()]);
        assert_eq!(area.polygons.len(), 1);
        assert_eq!(
            area.polygons[0].iter().map(|r| r.len() as u64).collect::<Vec<_>>(),
            rings
        );
        assert_eq!(area.polygons[0][0][0], pair(&case["first"]));
    }
}

#[test]
fn altitudes_nan_where_there_is_none() {
    for case in fixture()["elevation"].as_array().unwrap() {
        let service = service();
        let points: Vec<f64> = case["points"].as_array().unwrap().iter().flat_map(pair).collect();
        let heights = run(service.elevations(&points)).unwrap();
        let expected: Vec<Option<f64>> = case["heights"].as_array().unwrap().iter().map(Value::as_f64).collect();

        assert_eq!(asked(&service), [case["url"].as_str().unwrap()]);
        assert_eq!(
            heights.iter().map(|h| (!h.is_nan()).then_some(*h)).collect::<Vec<_>>(),
            expected
        );
    }
}

#[test]
fn an_ogc_api_collections() {
    for case in fixture()["collections"].as_array().unwrap() {
        let service = service();
        let collections = run(ogc_api::collections(service.fetch(), case["url"].as_str().unwrap())).unwrap();
        let ids: Vec<&str> = collections.iter().map(|c| c.id.as_str()).collect();
        let first = &case["first"];
        let c = &collections[0];

        assert_eq!(asked(&service), [case["asked"].as_str().unwrap()]);
        assert_eq!(
            ids,
            case["ids"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap())
                .collect::<Vec<_>>()
        );
        assert_eq!(c.title, first["title"].as_str().unwrap());
        assert_eq!(c.item_type.as_deref(), first["itemType"].as_str());
        assert_eq!(c.storage_crs.as_deref(), first["storageCrs"].as_str());
        assert_eq!(c.crs.len() as u64, first["crs"].as_u64().unwrap());
        assert_eq!(c.tiles.as_deref(), first["tiles"].as_str());

        let bounds: Vec<f64> = first["bounds"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect();

        assert_eq!(c.bounds.unwrap()[..], bounds[..]);
    }
}

#[test]
fn the_geoplateforme_wmts_capabilities() {
    let capabilities = wmts::read(&std::fs::read(fixtures().join("services/wmts-capabilities.xml")).unwrap()).unwrap();
    let ids: Vec<&str> = capabilities.layers.iter().map(|l| l.identifier.as_str()).collect();
    let plan = &capabilities.layers[0];
    let set = &capabilities.matrix_sets[0];

    assert_eq!(
        ids,
        [
            "GEOGRAPHICALGRIDSYSTEMS.PLANIGNV2.L93",
            "ORTHOIMAGERY.ORTHOPHOTOS.LOW_RES.CRS84"
        ]
    );
    assert_eq!(plan.title, "Plan IGN v2 Lambert93");
    assert_eq!(plan.formats, ["image/jpeg"]);
    assert_eq!(plan.bounds, Some([-5.14151, 41.3274, 9.55802, 51.0897]));
    assert_eq!(plan.links[0].matrix_set, "2154_10cm_6_20");
    assert_eq!(plan.links[0].limits.len(), 15);
    assert_eq!(
        (
            plan.links[0].limits[0].min_col,
            plan.links[0].limits[0].min_row,
            plan.links[0].limits[0].max_col
        ),
        (0.0, 5.0, 1.0)
    );
    assert_eq!(set.identifier, "2154_10cm_6_20");
    assert_eq!(set.crs, "EPSG:2154");
    assert_eq!(set.matrices.len(), 15);
    assert_eq!(set.matrices[0].scale_denominator, 11_702_857.142_857_144);
    assert_eq!(set.matrices[0].top_left, [0.0, 12_000_000.0]);
    assert_eq!(capabilities.matrix_sets[1].crs, "IGNF:WGS84G");
}
