//! The COLLADA module (`isard_collada_bg.wasm`): a model layer's COLLADA document (`addModels({ format: 'collada' })`)
//! run in the decoding workers in one call, as the threads run it natively (`isard_layers::city::models::file`): its
//! textures downloaded through the `Fetch` port of `isard-system::web` (at the URL the page gave for each, else next to
//! the document), the document decoded by `isard-graphic-engine::formats::collada`, its images decoded by the browser
//! (`createImageBitmap`, straight alpha) beside the words the engine reads back. The document itself is downloaded by
//! the worker while this module loads (a map's first COLLADA model is the module's first task: downloaded after it,
//! the model would wait for both, one after the other). Fetched with the first COLLADA model, so that the 3D Tiles
//! module every 3D Tiles page loads does not carry the XML reader. Only the JavaScript boundary is here.

use isard_layers::city::models::file;
use isard_system::DecodeSize;
use isard_system::web::{Browser, console, images, rules};
use js_sys::{Array, BigUint64Array, Object, Promise, Reflect};
use std::collections::HashMap;
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, future_to_promise};

#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r"
/** A COLLADA model: its words for the engine (`Mesh::to_words`), its images emptied there and given apart decoded,
 * one per index of the mesh's images, and what the reply transfers (the words' buffer, each bitmap) */
export interface ColladaOutput {
  words: BigUint64Array<ArrayBuffer>;
  images: (ImageBitmap | null)[];
  transfer: Transferable[];
}
";

/// A model layer's COLLADA document run: `content`, the document at `url` the worker downloaded while this module
/// loaded, its textures downloaded side by side (each at the URL `images` gives for its path, the `blob:` URL of bytes
/// given with the layer, else next to the document; one that fails left out, its material taking its color),
/// decoded at rest, y-up turned to z-up, its images decoded by the browser (one that does not decode null, said)
///
/// # Errors
///
/// The document is not XML, not COLLADA or has no mesh in its scene, or `signal`
/// aborted the task while its textures downloaded
#[wasm_bindgen(js_name = runColladaTask, unchecked_return_type = "Promise<ColladaOutput>")]
pub fn run_collada_task(
    url: String,
    content: &[u8],
    #[wasm_bindgen(unchecked_param_type = "Record<string, string>")] images: &JsValue,
    signal: web_sys::AbortSignal,
) -> Promise {
    let document = content.to_vec();
    let given = given_urls(images);

    future_to_promise(async move {
        let fetch = Browser::new(Some(signal.clone()));
        let decoded = file::decode_collada(&fetch, &url, &document, &given).await;

        if signal.aborted() {
            return Err(signal.reason());
        }

        let mut mesh = decoded.map_err(|e| JsError::new(&format!("{url}: {e}")))?;
        let encoded = std::mem::take(&mut mesh.images);

        // The words carry the images' media types only, the images go apart
        mesh.images = encoded
            .iter()
            .map(|(_, mime)| (Rc::from(&[][..]), mime.clone()))
            .collect();

        output(&url, &mesh.to_words(), &encoded).await
    })
}

/// The headers the page adds to its requests by URL prefix (`setRequestHeaders`): `prefixes[i]` with `counts[i]` name
/// and value pairs, in order, flattened into `pairs`
#[wasm_bindgen(js_name = setRequestHeaders)]
pub fn set_request_headers(prefixes: Vec<String>, counts: Vec<u32>, pairs: Vec<String>) {
    rules::set_request_headers(prefixes, counts, pairs);
}

/// `check(url)`: false where a request may not go (`setAllowedOrigins`, reported by it); none for any
#[wasm_bindgen(js_name = setUrlCheck)]
pub fn set_url_check(check: Option<js_sys::Function>) {
    rules::set_url_check(check);
}

/// The URL the page gave for each texture's path (`ModelOptions.images`, made `blob:` URLs); a value not text left out
fn given_urls(images: &JsValue) -> HashMap<String, String> {
    if !images.is_object() {
        return HashMap::new();
    }

    Object::entries(images.unchecked_ref())
        .iter()
        .filter_map(|entry| {
            let entry = Array::from(&entry);

            Some((entry.get(0).as_string()?, entry.get(1).as_string()?))
        })
        .collect()
}

/// The model as JavaScript (`ColladaOutput`): its images decoded by the browser side by side (their decodings all
/// started before the first is awaited); one that does not decode is null, its material taking its color (said)
async fn output(url: &str, words: &[u64], encoded: &[(Rc<[u8]>, String)]) -> Result<JsValue, JsValue> {
    let started: Vec<_> = encoded
        .iter()
        .map(|(bytes, mime)| images::encoded(bytes, mime).and_then(|blob| images::decoding(&blob, DecodeSize::Own)))
        .collect();
    let (decoded, transfer) = (Array::new(), Array::new());
    let words = BigUint64Array::from(words);

    transfer.push(&words.buffer());
    for decoding in started {
        let image = match decoding {
            Ok(promise) => JsFuture::from(promise).await.map_err(|e| images::unreadable(&e)),
            Err(error) => Err(error),
        };

        match image {
            Ok(image) => {
                transfer.push(&image);
                decoded.push(&image);
            }
            Err(error) => {
                console::warn(&format!("isard: {url}: a texture: {error}"));
                decoded.push(&JsValue::NULL);
            }
        }
    }

    let out = Object::new();

    Reflect::set(&out, &"words".into(), &words)?;
    Reflect::set(&out, &"images".into(), &decoded)?;
    Reflect::set(&out, &"transfer".into(), &transfer)?;

    Ok(out.into())
}
