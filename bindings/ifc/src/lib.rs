//! The IFC module (`isard_ifc_bg.wasm`): IFC files (`addModels({ format: 'ifc' })`) read by
//! `isard-layers::city::ifc` for the decoding workers, fetched with the first IFC model, so that no module every page
//! loads carries the STEP reader. The worker opens the file (`IfcFile`), meshes it with web-ifc storey by storey (its
//! geometry has no reader in Rust), hands each storey's parts over as plain arrays and gets
//! back its primitives in words (`Mesh::to_words`, as the threads hand a model over natively), so that the first
//! storey is drawn before the others are meshed; with the first, what the layer keeps of the file in JSON (where it
//! stands, its storeys, its elements). The file stays open in the worker until the layer goes: an element's
//! properties are read from it when the element is picked. Only the JavaScript boundary is here.

use glam::DVec3;
use isard_data::features::PropertyValue;
use isard_layers::city::ifc::{self, Document, Model, Part, PlacedBy};
use serde_json::{Value, json};
use std::collections::HashMap;
use wasm_bindgen::prelude::*;

/// An IFC file kept open by the decoding worker that read it, for its model layer
#[wasm_bindgen]
pub struct IfcFile {
    document: Document,
    model: Model,
    /// Each element's index in `model.elements`, by its IFC number
    features: HashMap<u32, u32>,
    /// The anchor of the storeys meshed so far (the first one's center), given to the next ones
    anchor: Option<DVec3>,
}

#[wasm_bindgen]
impl IfcFile {
    /// The IFC file of `document`'s bytes, its model read (its storeys, elements, placing), its properties left for
    /// when asked
    ///
    /// # Errors
    ///
    /// Not an IFC file
    #[wasm_bindgen(constructor)]
    pub fn new(document: &[u8]) -> Result<Self, JsError> {
        let document = Document::read(document).map_err(error)?;
        let model = document.model().map_err(error)?;
        let features = model.elements.iter().zip(0_u32..).map(|(e, k)| (e.id, k)).collect();

        Ok(Self {
            document,
            model,
            features,
            anchor: None,
        })
    }

    /// How many storeys the model has (those of `summary`, from the lowest up)
    #[wasm_bindgen(getter, js_name = storeyCount)]
    #[must_use]
    pub fn storey_count(&self) -> u32 {
        u32::try_from(self.model.storeys.len()).unwrap_or(u32::MAX)
    }

    /// The IFC numbers of the elements of storey `storey`, for web-ifc to mesh (none past the last storey)
    #[wasm_bindgen(js_name = storeyElements)]
    #[must_use]
    pub fn storey_elements(&self, storey: u32) -> Vec<u32> {
        self.model
            .storeys
            .get(storey as usize)
            .map(|s| s.elements.iter().map(|&e| self.model.elements[e as usize].id).collect())
            .unwrap_or_default()
    }

    /// One storey's parts as web-ifc meshed them, one after the other, put together into the storey's primitives in
    /// words (`Mesh::to_words`, a primitive per color, each vertex its element's index): the IFC number of each one's
    /// product (`ids`; a part of a product that is not an element left out), its color (`colors`, four each), its
    /// vertices (`vertex_counts` of `positions`, x, y, z in metres in the model's y-up frame, its north toward +z) and
    /// triangles (`index_counts` of `indices`); `shift` web-ifc's move of the model toward the origin. Every storey's
    /// primitives about the first one's anchor
    ///
    /// # Errors
    ///
    /// The parts' arrays do not add up
    #[wasm_bindgen(js_name = meshStorey)]
    #[expect(
        clippy::too_many_arguments,
        reason = "the parts as flat arrays, the way they cross to WebAssembly"
    )]
    pub fn mesh_storey(
        &mut self,
        ids: &[u32],
        colors: &[f32],
        vertex_counts: &[u32],
        positions: &[f32],
        index_counts: &[u32],
        indices: &[u32],
        shift: &[f64],
    ) -> Result<Box<[u64]>, JsError> {
        let (mut vertex, mut index) = (0_usize, 0_usize);
        let mut parts = Vec::with_capacity(ids.len());

        for (k, &id) in ids.iter().enumerate() {
            let vertices = *vertex_counts
                .get(k)
                .ok_or_else(|| error("vertexCounts: one per part"))? as usize
                * 3;
            let triangles = *index_counts.get(k).ok_or_else(|| error("indexCounts: one per part"))? as usize;
            let part_positions = positions
                .get(vertex..vertex + vertices)
                .ok_or_else(|| error("positions: fewer than counted"))?;
            let part_indices = indices
                .get(index..index + triangles)
                .ok_or_else(|| error("indices: fewer than counted"))?;
            let color = colors
                .get(k * 4..k * 4 + 4)
                .ok_or_else(|| error("colors: four per part"))?;

            vertex += vertices;
            index += triangles;
            if let Some(&feature) = self.features.get(&id) {
                parts.push(Part {
                    feature,
                    color: [color[0], color[1], color[2], color[3]],
                    positions: part_positions.to_vec(),
                    indices: part_indices.to_vec(),
                });
            }
        }
        if let [x, y, z, ..] = *shift {
            self.model.placing.shift = [x, y, z];
        }

        let (mesh, _) = ifc::mesh(&parts, &self.model, self.anchor);

        if !mesh.primitives.is_empty() {
            self.anchor = Some(mesh.anchor);
        }

        Ok(mesh.to_words())
    }

    /// What the layer keeps of the model, as JSON: its `place` (none when the file says nothing; web-ifc's shift that
    /// of the storeys meshed), its `storeys` (name, elevation, elements) and its `elements` (`class`, `name`, `storey`)
    #[must_use]
    pub fn summary(&self) -> String {
        let model = &self.model;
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
            .map(|e| json!({ "class": e.class, "name": e.name, "storey": e.storey }))
            .collect();

        json!({ "place": place, "storeys": storeys, "elements": elements }).to_string()
    }

    /// The properties of element `element` (an index of `summary`'s `elements`, a picked feature), as JSON: its
    /// attributes (`"Attributes"`) and each of its property and quantity sets, by name, each value by its name; `{}`
    /// past the last element
    #[must_use]
    pub fn properties(&self, element: u32) -> String {
        let Some(element) = self.model.elements.get(element as usize) else {
            return "{}".to_owned();
        };
        let sets: serde_json::Map<String, Value> = self
            .document
            .properties(element.id)
            .into_iter()
            .map(|(set, values)| {
                let values = values
                    .into_iter()
                    .map(|(name, value)| (name, property(&value)))
                    .collect();

                (set, Value::Object(values))
            })
            .collect();

        Value::Object(sets).to_string()
    }
}

/// A property's value as JSON
fn property(value: &PropertyValue) -> Value {
    match value {
        PropertyValue::Text(text) => Value::from(text.as_str()),
        PropertyValue::Number(number) => Value::from(*number),
        PropertyValue::Bool(b) => Value::from(*b),
        PropertyValue::Null => Value::Null,
    }
}

/// The error thrown to JavaScript
fn error(message: impl std::fmt::Display) -> JsError {
    JsError::new(&format!("isard: {message}"))
}
