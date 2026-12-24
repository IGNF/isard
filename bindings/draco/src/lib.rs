//! The Draco module (`isard_draco_bg.wasm`): Draco-compressed geometry decoded by
//! `isard-graphic-engine::formats::draco` for the decoding workers, fetched with the first file that has some. The 3D
//! Tiles module hands a file back with its Draco primitives (`TaskHandOver.requests`) and runs its task again with their
//! geometry (`runTiles3dTask`, `runModelTask`); this module only decodes the geometry, as Cesium's `decodeDraco.js` and three.js's
//! `DRACOLoader` do. Only the JavaScript boundary is here.

use isard_graphic_engine::formats::draco::{self, Geometry, Request};
use js_sys::{Float32Array, Object, Reflect, Uint8Array, Uint32Array};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r#"
/**
 * A Draco-compressed primitive of a tile (`KHR_draco_mesh_compression`), or its points
 * (`3DTILES_draco_point_compression`), as the 3D Tiles module hands it over (`TaskHandOver.requests`)
 */
export interface DracoRequest {
  mesh: number;
  primitive: number;
  data: Uint8Array<ArrayBuffer>;
  /** Draco attribute ids */
  position: number;
  uv?: number;
  color?: number;
  normal?: number;
  /** A point cloud: no triangles */
  points?: boolean;
}

/** The geometry of a request: positions, uv, colors and normals as stored, triangles (not for points) */
export interface DracoGeometry {
  mesh: number;
  primitive: number;
  positions: Float32Array<ArrayBuffer>;
  uvs?: Float32Array<ArrayBuffer>;
  indices?: Uint32Array<ArrayBuffer>;
  colors?: Float32Array<ArrayBuffer>;
  normals?: Float32Array<ArrayBuffer>;
}
"#;

/// The geometry of a Draco request (`DracoRequest`), for the 3D Tiles module's `runTiles3dTask` and `runModelTask`
///
/// # Errors
///
/// The request lacks a field, or its stream cannot be decoded
#[wasm_bindgen(js_name = decodeDraco, unchecked_return_type = "DracoGeometry")]
pub fn decode_draco(
    #[wasm_bindgen(unchecked_param_type = "DracoRequest")] request: &JsValue,
) -> Result<Object, JsValue> {
    let geometry = draco::decode(&request_of(request)?).map_err(|e| JsError::new(&e))?;

    geometry_object(&geometry)
}

/// A request as the 3D Tiles module wrote it
fn request_of(request: &JsValue) -> Result<Request, JsValue> {
    let get = |key: &str| Reflect::get(request, &key.into());
    let number = |key: &str| -> Result<Option<f64>, JsValue> { Ok(get(key)?.as_f64()) };
    let required = |key: &str| -> Result<f64, JsValue> {
        number(key)?.ok_or_else(|| JsError::new(&format!("DracoRequest without {key}")).into())
    };
    let id = |key: &str| -> Result<Option<u32>, JsValue> { Ok(number(key)?.map(|v| v as u32)) };

    Ok(Request {
        mesh: required("mesh")? as usize,
        primitive: required("primitive")? as usize,
        data: get("data")?
            .dyn_into::<Uint8Array>()
            .map_err(|_| JsError::new("DracoRequest without data"))?
            .to_vec(),
        position: required("position")? as u32,
        uv: id("uv")?,
        color: id("color")?,
        normal: id("normal")?,
        points: get("points")?.is_truthy(),
    })
}

/// A geometry as JavaScript (`DracoGeometry`), its empty arrays left out
fn geometry_object(geometry: &Geometry) -> Result<Object, JsValue> {
    let out = Object::new();
    let set = |key: &str, value: &JsValue| Reflect::set(&out, &key.into(), value).map(|_| ());

    set("mesh", &(geometry.mesh as u32).into())?;
    set("primitive", &(geometry.primitive as u32).into())?;
    set("positions", &Float32Array::from(&geometry.positions[..]))?;

    for (key, values) in [
        ("uvs", &geometry.uvs),
        ("colors", &geometry.colors),
        ("normals", &geometry.normals),
    ] {
        if !values.is_empty() {
            set(key, &Float32Array::from(&values[..]))?;
        }
    }
    if !geometry.indices.is_empty() {
        set("indices", &Uint32Array::from(&geometry.indices[..]))?;
    }

    Ok(out)
}
