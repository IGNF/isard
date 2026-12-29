//! The regrid module (`isard_regrid_bg.wasm`): a Web Mercator vector tile made from the tiles of a source in another
//! grid (`isard_layers::vector_tiles::regrid`, the one the native threads run in the tile's task). Loaded by a task
//! worker beside the vector tiles module with the first such tile (`packages/typescript/src/cartography/regrid.ts`),
//! so that a map without one never downloads or compiles the projections; the source tiles are read by the worker,
//! through its cache of tiles. A source is read from its URL once (its grid's JSON, its levels made ready) and kept
//! for its next tiles (`SOURCES`).

use isard_layers::vector_tiles::regrid::Regrid;
use js_sys::{Array, Function, Promise, Uint8Array};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

thread_local! {
    /// The sources read, each by the part of its tiles' URLs that names it (`Regrid::asked`): a few for a map, kept
    /// for the worker's life
    static SOURCES: RefCell<HashMap<String, Rc<Regrid>>> = RefCell::new(HashMap::new());
}

/// The source named by the part `named` of a tile's URL, read the first time
fn source(named: &str) -> Result<Rc<Regrid>, String> {
    if let Some(known) = SOURCES.with_borrow(|sources| sources.get(named).cloned()) {
        return Ok(known);
    }

    let read = Rc::new(Regrid::of_source(named)?);

    SOURCES.with_borrow_mut(|sources| sources.insert(named.to_owned(), Rc::clone(&read)));

    Ok(read)
}

/// The tile at `url` (a `regrid:` URL, `Regrid::template`), made from its source's tiles, each read by `read` (its
/// URL given: a promise of its bytes, undefined for none there): the bytes of a vector tile, undefined where the
/// source has nothing
///
/// # Errors
///
/// `url` was not written by `Regrid::template`, or its grid's CRS is not built in; what `read` failed with; a
/// malformed source tile
#[wasm_bindgen(
    js_name = regriddedTile,
    unchecked_return_type = "Uint8Array<ArrayBuffer> | undefined"
)]
pub async fn regridded_tile(
    url: String,
    #[wasm_bindgen(unchecked_param_type = "(url: string) => Promise<Uint8Array | undefined>")] read: Function,
) -> Result<JsValue, JsValue> {
    let Some((named, tile)) = Regrid::asked(&url).map_err(|e| JsError::new(&e))? else {
        return Err(JsError::new(&format!("isard: {url}: not a tile of a source in another grid")).into());
    };
    let regrid = source(named).map_err(|e| JsError::new(&e))?;
    let sources = regrid.sources(tile);
    let reads = Array::new();

    for source in &sources {
        reads.push(&read.call1(&JsValue::NULL, &JsValue::from_str(&source.url))?);
    }

    let bodies = JsFuture::from(Promise::all(&reads)).await?;
    let bodies: Vec<Vec<u8>> = bodies
        .unchecked_ref::<Array>()
        .iter()
        .map(|body| body.dyn_ref().map_or_else(Vec::new, Uint8Array::to_vec))
        .collect();
    let made = regrid
        .tile(tile, &sources, &bodies)
        .map_err(|e| JsError::new(&format!("isard: {url}: {e}")))?;

    Ok(if made.is_empty() {
        JsValue::UNDEFINED
    } else {
        Uint8Array::from(made.as_slice()).into()
    })
}
