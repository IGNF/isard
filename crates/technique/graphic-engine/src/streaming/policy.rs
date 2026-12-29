//! Technique · streaming: what a source asks of its streaming besides the defaults. It does not know which source
//! asks.

/// Levels under a node still loading that are searched for loaded descendants to stand in for it, for a source that
/// asks for it (`Policy::replacing_levels`). It is MapLibre's `TileManager.maxOverzooming` (`tile_manager.ts`, 3),
/// which bounds the search of `_retainLoadedChildren`. Three levels are up to 64 tiles in place of one. Deeper, there
/// would be more tiles to draw for a gap already covered
pub const REPLACING_LEVELS: u32 = 3;

/// Levels up from a node nothing covers yet to the coarse node asked for first, for a source that asks for it
/// (`Policy::cover_levels`). It arrives fast, and covers the area while the fine nodes load. Two levels up, one tile
/// stands for 16.
///
/// MapLibre native has the same rule with 4 levels (`DEFAULT_PREFETCH_ZOOM_DELTA`, `include/mln/util/constants.hpp`,
/// android-v13.8.1), so one tile for 256. For the 79 raster tiles of a view of 1920 by 1080 CSS pixels at a pitch of
/// 60 degrees, 1, 2, 3 and 4 levels ask for 27, 17, 9 and 5 more tiles
/// (`crates/domain/layers/tests/streaming_constants.rs`). 2 shows a picture four times sharper than 4 for 12 requests
/// more, and remains a choice
pub const COVER_LEVELS: u32 = 2;

/// Siblings out of view in flight at most, for a source that asks for them (`Policy::siblings`), so that the
/// bandwidth stays for what is on screen.
///
/// The other engines have no such count, and load all the siblings or none. 3DTilesRendererJS (`loadSiblings`,
/// `TilesRendererBase.js`, 0.5.5) and cesium-native (`TilesetOptions::preloadSiblings`, 0.68.0) load them all by
/// default. CesiumJS (`Cesium3DTileset.loadSiblings`, 1.148.1) loads none by default. The value remains a choice
/// between the two
pub const SIBLINGS: usize = 4;

/// What a source asks of its streaming besides the defaults. Each part is off in `Policy::default()`. The vector
/// tiles keep it so, and the rasters set all those of a pool of tiles (`isard_layers::xyz::tiles`)
#[derive(Clone, Copy, Debug, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent parts of a source's policy, not a state machine"
)]
pub struct Policy {
    /// Contents held at most, those asked for counted, for a source whose pool has a fixed number of slots.
    /// `usize::MAX` is no cap. The least recently drawn content is let go to make room, and nothing more is asked for once
    /// every content is drawn, so that a grazing view keeps its nearest nodes. A node whose content is out of date
    /// (`Streaming::invalidate`) needs no room, since the new content takes the place of the old one
    pub max_contents: usize,
    /// Levels up from a node that nothing loaded covers yet to the coarse node asked for first (`COVER_LEVELS`), or 0 for
    /// none. With it, a node waiting after a failure has its nearest ancestor that can load asked for, and the request of
    /// an ancestor of a wanted node is not cancelled. 3DTilesRendererJS also loads the shallow tiles first, its default
    /// order (`errorPriorityCallback`) taking the largest error first
    pub cover_levels: u32,
    /// Levels under a node still loading that are searched for loaded descendants (`REPLACING_LEVELS`). They stand in for
    /// the node where they tile it whole, or where none of its ancestors is loaded. Otherwise its nearest loaded ancestor
    /// stands in, as in Cesium. With 0, nothing is searched, and the nodes drawn before inside the node stand in before
    /// its ancestor
    pub replacing_levels: u32,
    /// Whether the requests are halved for a while when the server asks for fewer (`Streaming::throttled`). Without it, a
    /// refused request only fails
    pub throttle: bool,
    /// Whether `Streaming::keep` may keep nodes besides the view's, such as a flight's destination or the relief round the
    /// observers of a viewshed. They are asked for after the view's, held, and never drawn
    pub keep: bool,
    /// Whether the levels flown through are skipped while the view flies to the nodes kept (`Streaming::fly`). Only the
    /// covers, the wanted nodes too coarse to have one and the destination are then asked for. Cesium loads a flight's
    /// destination ahead too (`Cesium3DTileset.preloadFlightDestinations`). Without it, nodes are asked for as at any
    /// move
    pub skip_flown_levels: bool,
    /// Whether the nodes refined on the way to the wanted ones are asked for too, in the same order of priority. Their
    /// content stands in while their children load, as Cesium's base traversal loads each level it goes through. The 3D
    /// Tiles ask for it
    pub ask_refined: bool,
    /// Children out of view of the nodes refined that are in flight at most (`SIBLINGS`), or 0 for none. They are asked for
    /// once every node of the view is, while the engine's memory has room (`Streaming::siblings_room`), so that turning
    /// the camera finds them ready. The 3D Tiles ask for it, as 3DTilesRendererJS does with `loadSiblings`
    pub siblings: usize,
    /// Weight of the nodes selected at most, such as the splats of the 3D Tiles or the points of a point cloud.
    /// `usize::MAX` is no budget, and the traversal then goes depth first. With a budget, the nodes are taken by priority,
    /// and each is refined only while its own weight and that of the nodes selected before it stay within the budget, as
    /// with Potree's `pointBudget`. Past it, a node that its children replace is drawn as it is, and one that adds to its
    /// parent is left out. The weight of a node is that of its content, told by the source when the node joins the tree
    /// (`Source::weight`) or once the content is loaded (`Streaming::weigh`)
    pub max_weight: usize,
    /// Requests a second at most, or infinity for no limit. The Géoplateforme's point clouds set it, as that server allows
    /// ten. The requests go one at a time, evenly spaced. Sending a second's worth at once, then the next second's on top,
    /// went past the server's limit, which answered 429
    pub requests_per_second: f64,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            max_contents: usize::MAX,
            cover_levels: 0,
            replacing_levels: 0,
            throttle: false,
            keep: false,
            skip_flown_levels: false,
            ask_refined: false,
            siblings: 0,
            max_weight: usize::MAX,
            requests_per_second: f64::INFINITY,
        }
    }
}
