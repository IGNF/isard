//! A WFS followed as the camera moves (`followWfs`): the features of the tiles in view, at one level, each tile a box
//! asked for (`sources::wfs`), as `OpenLayers`' `loadingstrategy.tile` and iTowns' `WFSSource` do; a box asked for at
//! each move (`bbox`) would ask everything again.
//!
//! The tiles are a quadtree streamed by the engine (`isard_graphic_engine::streaming`) whose only level with content is
//! the one followed: the streaming says which tiles to ask for (the nearest first), which requests to cancel (tiles
//! left behind) and which tiles to let go (its least recently seen past `kept`: the cache). What a tile holds (its
//! features in columns) is the page's: it is read where the page downloads it, and the tiles shown gathered there into
//! the layer's data, one feature once by its id where it crosses tiles (`isard_data::features::gather`).

use super::sources::wfs::GetFeature;
use glam::DVec3;
use isard_graphic_engine::streaming::{Motion, Streaming};
use isard_map::camera::View;
use isard_map::camera::tiles::key_tile;
use isard_map::camera::tiles::{ReliefTops, StreamedTiles, TileMeasure};
use isard_map::ground::pyramid::{MAX_LEVEL, RASTER_PIXELS, XyzSource};
use isard_map::map::failures::LayerFailures;
use isard_system::FetchError;
use isard_system::ports::fetch::has_body;
use isard_system::retry::{AskAgain, ask_again};
use std::f64::consts::PI;

/// How far the tiles are asked for, in distances from the camera to the view's center: the same whatever the map's
/// quality (a box asked for far off fills the server and the layer for little seen)
pub const FOLLOW_REACH: f64 = 3.0;
/// Tiles held at most, those asked for counted: a view to the horizon has hundreds, the nearest are asked
pub const MAX_TILES: usize = 48;
/// The size on screen a tile of the level followed must come near to be asked (CSS pixels): a tile far down a tilted
/// view, which would show under half of it, is left out (`TileMeasure::reaches_first_level`): twice the size a raster
/// tile is refined at (`RASTER_PIXELS`)
const FOLLOW_PIXELS: f64 = 2.0 * RASTER_PIXELS;
/// The level of the tiles followed unless the page says (`FollowWfsOptions.zoom`): some 1.2 km at the latitude of Paris
pub const ZOOM: u8 = 15;
/// Features a tile at most unless the page says (`FollowWfsOptions.count`)
pub const COUNT: u32 = 5000;
/// Tiles kept loaded out of view unless the page says (`FollowWfsOptions.kept`)
pub const KEPT: usize = 64;

/// A WFS followed: its requests, the tiles' tree as the view streams it
pub struct Follow {
    /// The request of a tile's box (its `bounds` each tile's)
    request: GetFeature,
    source: XyzSource,
    streaming: Streaming<()>,
    /// The tiles last handed to the layer (`take_shown`), and whether a tile's features arrived or went since
    published: Vec<u32>,
    changed: bool,
    /// Which of its tiles' failures the page tells
    failures: LayerFailures,
}

/// The WFS services a map follows, each under the id it was given
#[derive(Default)]
pub struct Follows(std::collections::BTreeMap<u32, Follow>);

impl Follows {
    /// Follows the WFS features `request` asks for, by tiles of level `zoom`, `kept` tiles kept out of view: its id
    pub fn add(&mut self, request: GetFeature, zoom: u8, kept: usize) -> u32 {
        let id = self.0.keys().next_back().map_or(0, |id| id + 1);

        self.0.insert(id, Follow::new(request, zoom, kept));

        id
    }

    /// Stops following `id`
    pub fn remove(&mut self, id: u32) {
        self.0.remove(&id);
    }

    /// Brings follow `id`'s tiles to `view` under the relief's `tops` at `now` (ms): what the page downloads, cancels
    /// and drops; None for a follow stopped
    pub fn update(&mut self, id: u32, view: &View, tops: &ReliefTops, now: f64) -> Option<FollowWork> {
        Some(self.0.get_mut(&id)?.update(view, tops, now))
    }

    /// Follow `id`'s tiles shown, loaded, when the layer's features are to be set again (`Follow::take_shown`)
    pub fn take_shown(&mut self, id: u32) -> Option<Vec<u32>> {
        self.0.get_mut(&id)?.take_shown()
    }

    /// Follow `id`'s tile `node` arrived: false for the page to drop its features (`Follow::loaded`)
    pub fn arrived(&mut self, id: u32, node: u32) -> bool {
        self.0.get_mut(&id).is_some_and(|follow| follow.loaded(node))
    }

    /// Follow `id`'s tile `node` failed at `now` (ms), the server's answer of `status`: whether the page tells it
    /// (`Follow::failed`)
    pub fn failed(&mut self, id: u32, node: u32, status: Option<u16>, now: f64) -> bool {
        self.0
            .get_mut(&id)
            .is_some_and(|follow| follow.failed(node, status, now))
    }
}

/// What the page is asked to do after an update
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FollowWork {
    /// Tiles to download, the nearest first: their node and their URL
    pub load: Vec<(u32, String)>,
    /// The requests to cancel (by node): tiles left behind
    pub cancel: Vec<u32>,
    /// The tiles let go (by node): their features dropped
    pub unload: Vec<u32>,
    /// When to update again though the view does not move (ms, the clock of `now`): a request waiting its turn, a
    /// retry
    pub wake: Option<f64>,
}

impl Follow {
    /// Follows the features `request` asks for, by tiles of level `zoom` (`MAX_LEVEL` at most, the deepest a tile's key
    /// holds), keeping `kept` tiles out of view
    #[must_use]
    pub fn new(request: GetFeature, zoom: u8, kept: usize) -> Self {
        let zoom = zoom.min(MAX_LEVEL);
        // Every tile weighs 1: the streaming's budget of bytes kept counts tiles
        let mut streaming = Streaming::new(DVec3::ZERO, 1.0, kept);

        streaming.max_requests = MAX_TILES;
        // Those in view are counted with them
        streaming.policy.max_contents = kept.saturating_add(MAX_TILES);

        Self {
            request,
            source: XyzSource {
                first_level: zoom,
                deepest: zoom,
                refine_pixels: f64::MIN_POSITIVE,
            },
            streaming,
            published: Vec::new(),
            changed: false,
            failures: LayerFailures::default(),
        }
    }

    /// Brings the tiles to `view` (its tiles lifted to the relief's `tops`) at `now` (ms): what to download, cancel
    /// and drop
    pub fn update(&mut self, view: &View, tops: &ReliefTops, now: f64) -> FollowWork {
        let tiles = StreamedTiles {
            measure: TileMeasure::new(view, tops, FOLLOW_REACH),
            key_tile,
            // Above the level followed, a tile is refined only where that level shows large enough: the far tiles of
            // a tilted view, small on screen, are not asked
            refine_pixels: FOLLOW_PIXELS,
            first_level: self.source.first_level,
        };
        let wake = self.streaming.update(&self.source, &tiles, Motion::ARRIVED, now);
        let work = self.streaming.take_work();

        self.changed |= !work.unload.is_empty();
        FollowWork {
            load: work
                .load
                .iter()
                .map(|load| (load.node, self.tile_url(key_tile(load.key))))
                .collect(),
            cancel: work.cancel,
            unload: work.unload,
            wake,
        }
    }

    /// The features of tile `node` arrived: false when it is no longer wanted (cancelled meanwhile), for the page to
    /// drop them
    pub fn loaded(&mut self, node: u32) -> bool {
        // Kept or dropped by the page, its tiles' features changed
        self.changed = true;
        self.failures.arrived();
        self.streaming.loaded(node, (), 1).is_ok()
    }

    /// The request of tile `node` failed at `now` (ms). `status` is the server's answer, a success for one that is not
    /// features; None without an answer. Asked again after a pause, but for what the same request would get again
    /// (`ask_again`: a type name the server does not know, an answer that is not features) and where nothing is there.
    /// Whether the page, which has the error, tells it (`LayerFailures`): never where nothing is there, no error
    pub fn failed(&mut self, node: u32, status: Option<u16>, now: f64) -> bool {
        let body = status.map(has_body);
        let nothing_there = body == Some(Ok(false));
        let again = match body {
            None => AskAgain::Later,
            Some(Ok(false)) => AskAgain::Never,
            Some(Ok(true)) => ask_again(&FetchError::Unreadable("not features".to_owned())),
            Some(Err(error)) => ask_again(&error),
        };

        if again == AskAgain::Never {
            self.streaming.missing(node);
        } else {
            self.streaming.failed(node, now);
        }

        !nothing_there && self.failures.is_to_tell(now)
    }

    /// The tiles the view shows, loaded: those whose features the layer draws, the `MAX_TILES` most wanted (the
    /// streaming draws them in that order) so that a grazing view shows no more than those
    #[must_use]
    pub fn shown(&self) -> &[u32] {
        let drawn = self.streaming.drawn();

        &drawn[..drawn.len().min(MAX_TILES)]
    }

    /// The tiles shown, when the layer's features are to be set again: other tiles shown, or a tile's features arrived
    /// or dropped since the last call; None when the layer already has them
    pub fn take_shown(&mut self) -> Option<Vec<u32>> {
        let shown = self.shown();

        if !self.changed && shown == self.published.as_slice() {
            return None;
        }
        self.published = shown.to_vec();
        self.changed = false;

        Some(self.published.clone())
    }

    /// The URL of tile `z/x/y`'s box
    fn tile_url(&self, (z, x, y): (u8, u32, u32)) -> String {
        let n = f64::from(1u32 << z);
        let longitude = |x: f64| x * 360.0 - 180.0;
        // Not `isard_geodesy`'s, whose last digits differ: the visual tests answer a request from their recordings by
        // its URL
        let latitude = |y: f64| (PI * (1.0 - 2.0 * y)).sinh().atan() * 180.0 / PI;
        let (x, y) = (f64::from(x), f64::from(y));

        GetFeature {
            bounds: [
                longitude(x / n),
                latitude((y + 1.0) / n),
                longitude((x + 1.0) / n),
                latitude(y / n),
            ],
            ..self.request.clone()
        }
        .url()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feature_layers::sources::wfs::GEOPLATEFORME;
    use isard_map::camera::Camera;

    fn buildings(zoom: u8, kept: usize) -> Follow {
        let request = GetFeature {
            url: GEOPLATEFORME.to_owned(),
            type_name: "BDTOPO_V3:batiment".to_owned(),
            bounds: [0.0; 4],
            srs_name: None,
            count: 5000,
            start: 0,
            params: Vec::new(),
        };

        Follow::new(request, zoom, kept)
    }

    fn paris(lon: f64) -> View {
        let mut camera = Camera::new(lon, 48.8606, 15.6);

        camera.width = 1280.0;
        camera.height = 800.0;
        camera.pitch = 55.0;

        camera.view()
    }

    fn tiles(follow: &Follow, nodes: &[u32]) -> Vec<(u8, u32, u32)> {
        nodes
            .iter()
            .map(|&node| key_tile(follow.streaming.tree().key(node)))
            .collect()
    }

    #[test]
    fn the_tiles_asked_are_the_view_s_at_the_level_followed_the_nearest_first() {
        let mut follow = buildings(16, 64);
        let work = follow.update(&paris(2.3376), &ReliefTops::default(), 0.0);
        let asked: Vec<u32> = work.load.iter().map(|(node, _)| *node).collect();
        let tiles = tiles(&follow, &asked);

        assert!(!tiles.is_empty() && tiles.len() <= MAX_TILES);
        assert!(tiles.iter().all(|&(z, _, _)| z == 16));
        // Only those that show large enough (13 here), not every tile within the reach (35): far down the tilted view
        // a tile is too small to be worth its box
        assert!(tiles.len() < 20, "{}", tiles.len());
        // The view's center (2.3376, 48.8606) lies in tile 16/33193/22545
        assert!(tiles[..4].contains(&(16, 33193, 22545)));
        assert!(work.load[0].1.starts_with(GEOPLATEFORME));
        assert!(work.load[0].1.contains("&COUNT=5000"));
    }

    #[test]
    fn a_level_deeper_than_the_tiles_go_is_the_deepest() {
        let mut follow = buildings(200, 64);
        let work = follow.update(&paris(2.3376), &ReliefTops::default(), 0.0);
        let asked: Vec<u32> = work.load.iter().map(|(node, _)| *node).collect();

        assert!(tiles(&follow, &asked).iter().all(|&(z, _, _)| z == MAX_LEVEL));
        assert!(follow.tile_url((MAX_LEVEL, 0, 0)).contains("&BBOX="));
    }

    #[test]
    fn a_tile_s_box_is_asked_latitude_first_as_the_sdk_asked_it() {
        let follow = buildings(16, 64);
        let url = follow.tile_url((16, 33193, 22548));
        let bbox = url
            .split("&BBOX=")
            .nth(1)
            .and_then(|rest| rest.split('&').next())
            .unwrap();
        let (numbers, crs) = bbox.rsplit_once("%2C").unwrap();
        let numbers: Vec<f64> = numbers.split("%2C").map(|n| n.parse().unwrap()).collect();

        assert_eq!(crs, "urn%3Aogc%3Adef%3Acrs%3AEPSG%3A%3A4326");
        // The latitudes come from the platform's `sinh` and `atan`: equal to the last digits only
        let expected = [
            48.846_643_406_835_84,
            2.334_594_726_562_5,
            48.850_258_199_721_495,
            2.340_087_890_625,
        ];
        assert!(
            numbers.iter().zip(expected).all(|(n, e)| (n - e).abs() < 1e-9),
            "{numbers:?}"
        );
    }

    #[test]
    fn the_tiles_shown_are_those_loaded_and_the_requests_left_behind_are_cancelled() {
        let mut follow = buildings(16, 64);
        let tops = ReliefTops::default();
        let first = follow.update(&paris(2.3376), &tops, 0.0);
        let (node, _) = first.load[0];

        assert!(follow.loaded(node));
        follow.update(&paris(2.3376), &tops, 10.0);
        assert_eq!(follow.shown(), [node]);

        // Far to the east: the requests still in flight are cancelled once left behind a moment (the streaming's
        // `CANCEL_AFTER_MS`), the tile loaded kept out of view
        follow.update(&paris(4.0), &tops, 1000.0);
        let moved = follow.update(&paris(4.0), &tops, 1500.0);

        assert!(moved.cancel.len() >= first.load.len() - 1);
        assert!(!moved.cancel.contains(&node));
        assert!(!moved.unload.contains(&node));
        assert_eq!(follow.shown(), [0u32; 0]);
    }

    #[test]
    fn a_grazing_view_shows_no_more_tiles_than_recorded() {
        let mut follow = buildings(16, 64);
        let tops = ReliefTops::default();
        let mut camera = Camera::new(2.3376, 48.8606, 15.0);

        camera.width = 3840.0;
        camera.height = 2160.0;
        camera.pitch = 85.0;

        let view = camera.view();

        // Every tile asked is answered, the view kept until nothing more is asked
        for step in 0..20 {
            let work = follow.update(&view, &tops, f64::from(step) * 100.0);

            for (node, _) in &work.load {
                follow.loaded(*node);
            }
        }

        // 64 before the cap
        assert!(follow.shown().len() <= MAX_TILES, "{}", follow.shown().len());
    }

    #[test]
    fn past_the_tiles_kept_the_least_recently_seen_are_dropped() {
        let mut follow = buildings(16, 0);
        let tops = ReliefTops::default();
        let first = follow.update(&paris(2.3376), &tops, 0.0);

        for (node, _) in &first.load {
            assert!(follow.loaded(*node));
        }

        let moved = follow.update(&paris(4.0), &tops, 1000.0);
        let mut dropped = moved.unload.clone();
        let mut loaded: Vec<u32> = first.load.iter().map(|(node, _)| *node).collect();

        dropped.sort_unstable();
        loaded.sort_unstable();
        assert_eq!(dropped, loaded);
    }

    #[test]
    fn the_tiles_shown_are_handed_again_only_when_they_changed() {
        let mut follow = buildings(16, 64);
        let tops = ReliefTops::default();
        let first = follow.update(&paris(2.3376), &tops, 0.0);

        // Nothing loaded yet: the layer has no tile, as at its start
        assert_eq!(follow.take_shown(), None);
        assert!(follow.loaded(first.load[0].0));
        follow.update(&paris(2.3376), &tops, 10.0);
        assert_eq!(follow.take_shown(), Some(vec![first.load[0].0]));
        assert_eq!(follow.take_shown(), None);
        // A tile answered, even one no longer wanted, sets the features again
        follow.loaded(first.load[1].0);
        assert!(follow.take_shown().is_some());
    }

    #[test]
    fn a_tile_is_asked_again_only_when_the_same_request_may_get_another_answer() {
        let tops = ReliefTops::default();
        let asked_again = |status: Option<u16>| {
            let mut follow = buildings(16, 64);
            let (node, _) = follow.update(&paris(2.3376), &tops, 0.0).load[0];

            follow.failed(node, status, 0.0);
            // The view kept as it is: the first pause is a second
            (1..10).any(|step| {
                let work = follow.update(&paris(2.3376), &tops, f64::from(step) * 1000.0);

                // Nothing shallower is asked in its place
                assert!(
                    work.load
                        .iter()
                        .all(|(loaded, _)| tiles(&follow, &[*loaded])[0].0 == 16)
                );

                work.load.iter().any(|(loaded, _)| *loaded == node)
            })
        };

        for status in [None, Some(503), Some(429), Some(401), Some(403)] {
            assert!(asked_again(status), "{status:?}");
        }
        // A request it does not understand, nothing there, an answer that is not features
        for status in [400, 404, 204, 200] {
            assert!(!asked_again(Some(status)), "{status}");
        }
    }

    #[test]
    fn a_tile_with_nothing_there_is_no_failure_to_tell() {
        let mut follow = buildings(16, 64);
        let asked = follow.update(&paris(2.3376), &ReliefTops::default(), 0.0).load;

        assert!(!follow.failed(asked[0].0, Some(404), 0.0));
        assert!(!follow.failed(asked[1].0, Some(204), 0.0));
        // Nor does it silence the first failure
        assert!(follow.failed(asked[2].0, Some(503), 0.0));
    }

    #[test]
    fn a_failure_is_told_again_once_a_tile_arrived_and_a_minute_passed() {
        let mut follow = buildings(16, 64);
        let asked = follow.update(&paris(2.3376), &ReliefTops::default(), 0.0).load;

        assert!(follow.failed(asked[0].0, Some(503), 0.0));
        assert!(!follow.failed(asked[1].0, Some(503), 60_000.0));
        follow.loaded(asked[2].0);
        assert!(follow.failed(asked[3].0, Some(503), 60_000.0));
    }

    #[test]
    fn a_tile_cancelled_before_its_answer_is_not_kept() {
        let mut follow = buildings(16, 64);
        let tops = ReliefTops::default();
        let first = follow.update(&paris(2.3376), &tops, 0.0);

        follow.update(&paris(4.0), &tops, 1000.0);
        follow.update(&paris(4.0), &tops, 1500.0);
        assert!(!follow.loaded(first.load[0].0));
    }
}
