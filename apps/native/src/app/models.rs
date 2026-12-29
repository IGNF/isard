//! The model layers of the application's map: isard's built-in models, and the files its threads load
//! (`isard_layers::city::models::file`), their images decoded by the host's decoder, then the model put on the GPU by
//! the next frame

use super::backend::NativeBackend;
use super::native_map::NativeMap;
use isard_graphic_engine::formats::gltf::Mesh;
use isard_graphic_engine::renderer::images::{MeshImages, upload_images};
use isard_layers::city::models::file::ModelFormat;
use isard_layers::city::models::layer::{HeldModels, upload};
use isard_layers::city::models::{Glow, Instance, ModelLayer};
use isard_layers::city::native::decode_images;
use isard_layers::city::placed::models::{BuiltInModel, TreeColors};
use isard_map::ground::AltitudeReference;
use std::cell::RefCell;
use std::rc::Rc;

/// The model layers' files on their way
#[derive(Default)]
pub struct ModelFiles {
    /// The layers whose file has not arrived, with its URL
    loading: Vec<(u32, String)>,
    /// The models decoded with their images, by layer
    arrived: Rc<RefCell<Vec<(u32, Mesh, MeshImages)>>>,
}

impl<B: NativeBackend> NativeMap<B> {
    /// Adds a layer of the model file at `url`, loaded by the map's model tasks, standing at `instances`, their
    /// altitudes above `reference`; its id. A file that cannot be loaded is told
    /// and leaves the layer empty
    pub fn add_model_file(
        &mut self,
        url: &str,
        format: ModelFormat,
        (instances, reference): (Vec<Instance>, AltitudeReference),
    ) -> u32 {
        let mut layer = HeldModels::new(self.gpu(), ModelLayer::new(Vec::new(), reference));

        layer.models.set_instances(instances);
        layer.models.place_at(self.map_view.layered.map.time);

        let id = self.add_layer(layer);

        self.models.loading.push((id, url.to_owned()));
        if let Err(error) = self.map_view.layered.model_files.load(id, url, format) {
            self.model_failed(id, &error);
        }

        id
    }

    /// Adds a layer of the built-in model `name` (`BuiltInModel::of`), without instances, its part from `glow.from`
    /// metres up lit at night; its id
    ///
    /// # Errors
    ///
    /// When no built-in model has that name
    pub fn add_built_in_models(&mut self, name: &str, glow: Option<Glow>) -> Result<u32, String> {
        let model = BuiltInModel::of(name).ok_or_else(|| format!("no built-in model {name}"))?;
        let mesh = model.mesh(TreeColors::default());
        let gpu = self.gpu();
        let mut models = HeldModels::new(gpu, ModelLayer::new(Vec::new(), AltitudeReference::Ground));
        let (uploaded, reach) = upload(gpu, &mesh, Vec::new());

        models.models.glow = glow;
        models.models.place_at(self.map_view.layered.map.time);
        models.set_mesh(gpu, uploaded, None, reach);
        (self.map_view.redraw)();

        Ok(self.add_layer(models))
    }

    /// The files the threads finished: their images given to the host's decoder, which answers later
    pub(super) fn take_model_files(&mut self) {
        for (id, decoded) in self.map_view.layered.model_files.finished() {
            let mut mesh = match decoded {
                Ok(mesh) => mesh,
                Err(error) => {
                    self.model_failed(id, &error);
                    continue;
                }
            };
            let encoded = std::mem::take(&mut mesh.images);
            let (arrived, redraw) = (self.models.arrived.clone(), self.map_view.redraw.clone());

            decode_images(
                encoded,
                Box::new(move |images| {
                    arrived.borrow_mut().push((id, mesh, images));
                    redraw();
                }),
            );
        }
    }

    /// The models decoded put in the GPU's memory, each in its layer; whether a file is still on its way
    pub(super) fn receive_models(&mut self) -> bool {
        for (id, mut mesh, images) in self.models.arrived.take() {
            let url = self.models.done(id);
            let gpu = self.backend.memory();
            let images = upload_images(gpu, images, false, |e| {
                isard_system::platform::warn(&format!("Model {url}: a texture not read: {e}"));
            });
            let (uploaded, reach) = upload(gpu, &mesh, images);

            if let Some(layer) = self.map_view.layered.map.layers.layer_of_mut::<HeldModels>(id) {
                layer.set_mesh(gpu, uploaded, mesh.rig.take(), reach);
            }
        }

        !self.models.loading.is_empty()
    }

    /// The file of layer `id` could not be loaded or decoded: told, the layer left empty
    fn model_failed(&mut self, id: u32, error: &str) {
        self.map_view.layered.model_files.arrived(id);

        let url = self.models.done(id);

        isard_system::platform::error(&format!("Model {url}: {error}"));
    }
}

impl ModelFiles {
    /// The file of layer `id` is no longer on its way; its URL
    fn done(&mut self, id: u32) -> String {
        self.loading
            .iter()
            .position(|(layer, _)| *layer == id)
            .map_or_else(String::new, |at| self.loading.swap_remove(at).1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_layers::city::models::paths::Path;
    use isard_rhi::wgpu::frame::Wgpu;

    /// A model layer added when the map already has a time stands at it: the paths and the animation it is given after
    /// are read then, not in 1970
    #[test]
    fn a_model_added_after_the_map_s_time_is_given_follows_it() {
        let mut map = match NativeMap::<Wgpu>::headless((64, 64), 1.0) {
            Ok(map) => map,
            Err(error) => return eprintln!("skipped: no wgpu adapter ({error})"),
        };
        let time = 1_700_000_000_000.0;

        map.map_view.layered.map.time = time;

        let file = map.add_model_file("missing.glb", ModelFormat::Glb, (Vec::new(), AltitudeReference::Ground));
        let built_in = map.add_built_in_models("broadleaved", None).expect("a built-in tree");

        for id in [file, built_in] {
            let layer = map.layer_mut::<HeldModels>(id).expect("the layer added");

            // On a path of a minute round the map's time, along a meridian from 48 to 49 degrees north
            layer.models.set_instances(vec![Instance {
                lon: 2.0,
                lat: 48.0,
                altitude: 0.0,
                heading: 0.0,
                pitch: 0.0,
                roll: 0.0,
                scale: 1.0,
            }]);
            layer.models.set_paths(
                &[0],
                Path::parse(
                    &[time - 30_000.0, time + 30_000.0],
                    &[2.0, 48.0, 0.0, 2.0, 49.0, 0.0],
                    &[2],
                ),
            );

            assert!((layer.models.instances()[0].lat - 48.5).abs() < 0.01);
        }
    }
}
