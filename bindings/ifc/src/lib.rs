//! The IFC module (`isard_ifc_bg.wasm`): IFC files (`addModels({ format: 'ifc' })`) read by
//! `isard-layers::city::ifc` for the decoding workers, fetched with the first IFC model, so that no module every page
//! loads carries the STEP reader. The worker meshes the file with web-ifc (its geometry has no reader in Rust: decision
//! D1 of slice 19), hands the parts over as plain arrays, and gets back the model in words (`Mesh::to_words`, as the
//! threads hand a model over natively) and what the layer keeps of the file in JSON: where it stands, its storeys,
//! each primitive's storey, its elements and their properties. Only the JavaScript boundary is here.

use isard_layers::city::ifc::{self, Model, Part, PlacedBy, PropertyValue};
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;

/// An IFC file decoded: `document` its bytes; its parts as web-ifc meshed them, one after the other: the IFC number of
/// each one's product (`ids`; a part of a product that is not an element, an opening or a space, left out), its color
/// (`colors`, four each), its vertices (`vertex_counts` of `positions`, x, y, z in metres in the model's y-up frame,
/// its north toward +z) and triangles (`index_counts` of `indices`); `shift` web-ifc's move of it toward the origin.
/// Gives `[words, summary]`: the model in words, and in JSON its `place` (none when the file says nothing),
/// `storeys` (name, elevation, elements), `primitiveStoreys` and `elements` (`class`, `name`, `storey`, `properties`)
///
/// # Errors
///
/// Not an IFC file, or the parts' arrays do not add up
#[wasm_bindgen(js_name = decodeIfc)]
#[expect(
    clippy::too_many_arguments,
    reason = "the parts as flat arrays, the way they cross to WebAssembly"
)]
pub fn decode_ifc(
    document: &[u8],
    ids: &[u32],
    colors: &[f32],
    vertex_counts: &[u32],
    positions: &[f32],
    index_counts: &[u32],
    indices: &[u32],
    shift: &[f64],
) -> Result<DecodedIfc, JsValue> {
    let mut model = Model::read(document)?;
    let feature = |id: u32| model.elements.iter().position(|e| e.id == id);
    let (mut vertex, mut index) = (0_usize, 0_usize);
    let mut parts = Vec::with_capacity(ids.len());

    for (k, &id) in ids.iter().enumerate() {
        let vertices = *vertex_counts.get(k).ok_or("vertexCounts: one per part")? as usize * 3;
        let triangles = *index_counts.get(k).ok_or("indexCounts: one per part")? as usize;
        let part_positions = positions
            .get(vertex..vertex + vertices)
            .ok_or("positions: fewer than counted")?;
        let part_indices = indices
            .get(index..index + triangles)
            .ok_or("indices: fewer than counted")?;
        let color = colors.get(k * 4..k * 4 + 4).ok_or("colors: four per part")?;

        vertex += vertices;
        index += triangles;
        if let Some(feature) = feature(id) {
            parts.push(Part {
                feature: u32::try_from(feature).unwrap_or(u32::MAX),
                color: [color[0], color[1], color[2], color[3]],
                positions: part_positions.to_vec(),
                indices: part_indices.to_vec(),
            });
        }
    }
    if let [x, y, z, ..] = *shift {
        model.placing.shift = [x, y, z];
    }

    let (mesh, primitive_storeys) = ifc::mesh(&parts, &model);
    let summary = summary(&model, &primitive_storeys);

    Ok(DecodedIfc {
        words: mesh.to_words(),
        summary: summary.to_string(),
    })
}

/// What the layer keeps of a model, as JSON
fn summary(model: &Model, primitive_storeys: &[u32]) -> Value {
    let place = ifc::place(&model.placing).map(|p| {
        json!({
            "lonLat": [p.lon_lat.x, p.lon_lat.y],
            "elevation": p.elevation,
            "heading": p.heading,
            "from": if p.by == PlacedBy::Map { "map" } else { "site" },
        })
    });
    let storeys: Vec<Value> = model
        .storeys
        .iter()
        .map(|s| json!({ "name": s.name, "elevation": s.elevation, "elements": s.elements }))
        .collect();
    let elements: Vec<Value> = model
        .elements
        .iter()
        .zip(&model.properties)
        .map(|(e, properties)| {
            let sets: serde_json::Map<String, Value> = properties
                .iter()
                .map(|(set, values)| {
                    let values = values
                        .iter()
                        .map(|(name, value)| (name.clone(), property(value)))
                        .collect();

                    (set.clone(), Value::Object(values))
                })
                .collect();

            json!({ "class": e.class, "name": e.name, "storey": e.storey, "properties": sets })
        })
        .collect();

    json!({ "place": place, "storeys": storeys, "primitiveStoreys": primitive_storeys, "elements": elements })
}

/// A property's value as JSON
fn property(value: &PropertyValue) -> Value {
    match value {
        PropertyValue::Text(text) => Value::from(text.as_str()),
        PropertyValue::Number(number) => Value::from(*number),
        PropertyValue::Bool(b) => Value::from(*b),
        PropertyValue::None => Value::Null,
    }
}

/// A decoded IFC file, as JavaScript reads it: its model in words, its summary in JSON
#[wasm_bindgen(getter_with_clone)]
pub struct DecodedIfc {
    /// The model in words (`Mesh::to_words`)
    #[wasm_bindgen(readonly)]
    pub words: Box<[u64]>,
    /// What the layer keeps of the file, in JSON
    #[wasm_bindgen(readonly)]
    pub summary: String,
}
