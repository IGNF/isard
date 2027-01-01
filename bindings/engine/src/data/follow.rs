//! A WFS followed as the camera moves (`followWfs`): the tiles of its features the page downloads, cancels and drops,
//! chosen by the map (`isard_layers::feature_layers::follow`)

use crate::engine::Engine;
use wasm_bindgen::prelude::*;

/// What the page is asked to do for a WFS followed (`updateFollow`)
#[wasm_bindgen]
pub struct FollowAsks {
    /// The tiles to download (their nodes), the nearest first
    #[wasm_bindgen(getter_with_clone)]
    pub load: Vec<u32>,
    /// Their URLs
    #[wasm_bindgen(getter_with_clone)]
    pub urls: Vec<String>,
    /// The requests to cancel (by node): tiles left behind
    #[wasm_bindgen(getter_with_clone)]
    pub cancel: Vec<u32>,
    /// The tiles let go (by node): their features dropped
    #[wasm_bindgen(getter_with_clone)]
    pub unload: Vec<u32>,
    /// When to update again though the view does not move (ms, `performance.now()`'s clock): a request waiting its
    /// turn, a retry
    pub wake: Option<f64>,
}

#[wasm_bindgen]
impl Engine {
    /// Follows a WFS as the camera moves (`followWfs`, `isard_layers::feature_layers::follow`): the features of type
    /// `type_name` at `url` (a WFS 2.0 with GeoJSON output; undefined: the Géoplateforme's), in `srs_name` (undefined:
    /// EPSG:4326), `count` at most a tile, `params` added to each request (name, value, name, value…), by tiles of level
    /// `zoom`, `kept` tiles kept out of view (undefined: the follow's defaults). Its id, for `updateFollow`
    #[wasm_bindgen(js_name = addFollow)]
    #[expect(
        clippy::too_many_arguments,
        reason = "the options of `followWfs`, each from JavaScript"
    )]
    pub fn add_follow(
        &mut self,
        url: Option<String>,
        type_name: String,
        srs_name: Option<String>,
        count: Option<u32>,
        params: Vec<String>,
        zoom: Option<u8>,
        kept: Option<u32>,
    ) -> u32 {
        use isard_layers::feature_layers::{follow, sources::wfs};

        let mut values = params.into_iter();
        let params = std::iter::from_fn(|| Some((values.next()?, values.next()?))).collect();
        let request = wfs::GetFeature {
            url: url.unwrap_or_else(|| wfs::GEOPLATEFORME.to_owned()),
            type_name,
            bounds: [0.0; 4],
            srs_name,
            count: count.unwrap_or(follow::COUNT),
            start: 0,
            params,
        };
        let kept = kept.map_or(follow::KEPT, |kept| kept as usize);

        self.map_view
            .layered
            .follows
            .add(request, zoom.unwrap_or(follow::ZOOM), kept)
    }

    /// Brings follow `id`'s tiles to the view of the last frame: what the page downloads, cancels and drops; undefined
    /// for a follow stopped
    #[wasm_bindgen(js_name = updateFollow)]
    pub fn update_follow(&mut self, id: u32) -> Option<FollowAsks> {
        // The view of the last frame, or the camera's
        let nav = &self.map_view.layered.map.nav;
        let view = nav.drawn.clone().unwrap_or_else(|| nav.camera.view());
        let now = isard_system::platform::now();
        let work = self.map_view.layered.follows.update(id, &view, &nav.relief_tops, now)?;
        let (load, urls) = work.load.into_iter().unzip();

        Some(FollowAsks {
            load,
            urls,
            cancel: work.cancel,
            unload: work.unload,
            wake: work.wake,
        })
    }

    /// Follow `id`'s tiles the view shows, loaded (their nodes): those whose features the layer draws; undefined while
    /// the layer has them already (no other tile shown, no tile's features arrived or dropped since the last call)
    #[wasm_bindgen(js_name = followShown)]
    pub fn follow_shown(&mut self, id: u32) -> Option<Vec<u32>> {
        self.map_view.layered.follows.take_shown(id)
    }

    /// Follow `id`'s tile `node` arrived. True when it is still wanted; false for the page to drop its features
    #[wasm_bindgen(js_name = followArrived)]
    pub fn follow_arrived(&mut self, id: u32, node: u32) -> bool {
        self.map_view.layered.follows.arrived(id, node)
    }

    /// Follow `id`'s tile `node` failed: `status` the server's answer (a success: an answer that is not features),
    /// undefined without one. Asked again after a pause, unless the same request would get the same answer.
    /// True when the page is to tell this failure (`LayerFailures`)
    #[wasm_bindgen(js_name = followFailed)]
    pub fn follow_failed(&mut self, id: u32, node: u32, status: Option<u16>) -> bool {
        self.map_view
            .layered
            .follows
            .failed(id, node, status, isard_system::platform::now())
    }

    /// Stops following `id`
    #[wasm_bindgen(js_name = removeFollow)]
    pub fn remove_follow(&mut self, id: u32) {
        self.map_view.layered.follows.remove(id);
    }
}
