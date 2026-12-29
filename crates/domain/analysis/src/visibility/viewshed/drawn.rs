//! The viewshed drawn (`map.setViewshed`), the same for every backend: what the page set
//! (`crate::visibility::viewshed::Settings`), its passes of the frame declared by the analysis
//! (`Settings::frame`) and run by the renderer (`renderer::viewshed`), its cones' outline (`renderer::outlines`).

use crate::visibility::viewshed::{Reach, Settings};
use isard_graphic_engine::renderer::frame::Lists;
use isard_graphic_engine::renderer::graph::Target;
use isard_graphic_engine::renderer::outlines::Outlines;
use isard_graphic_engine::renderer::viewshed::Viewshed as Drawn;
use isard_map::camera::View;
use isard_rhi::memory::{Gpu, Object};

/// The viewshed set and what a frame draws of it
#[derive(Default)]
pub struct Viewshed {
    /// What the page set; None: no viewshed
    settings: Option<Settings>,
    /// Its targets, uniforms and lists on the GPU, while one is set
    drawn: Option<Drawn>,
    /// The cones' edges
    outlines: Outlines,
    /// This frame: the views of each observer's cube's faces
    faces: Vec<[View; 6]>,
}

impl Viewshed {
    /// The viewshed drawn from now on; None or no observer takes it off, its targets let go
    pub fn set(&mut self, settings: Option<Settings>) {
        self.settings = settings.filter(|settings| !settings.observers.is_empty());
        if self.settings.is_none() {
            self.drawn = None;
            self.faces.clear();
        }
    }

    /// Whether one is set: the camera's depth of the solid scene is then drawn for it
    #[must_use]
    pub fn wanted(&self) -> bool {
        self.settings.is_some()
    }

    /// The relief round each observer, loaded for it wherever the view is
    pub fn reaches(&self) -> impl Iterator<Item = Reach> + '_ {
        self.settings
            .iter()
            .flat_map(|settings| &settings.observers)
            .map(Reach::from)
    }

    /// The frame's passes seen from `view` on a canvas of `canvas` device pixels (`pixel_ratio` of them a CSS pixel),
    /// reading `camera_depth` (the camera's depth of the solid scene packed in a color). `ground` is the relief's
    /// altitude under a point as drawn there (degrees; 0 without relief), `sea` the sea level's there as the relief
    /// draws it, `exaggeration` the relief's (None: the map has none)
    pub fn prepare(
        &mut self,
        gpu: &dyn Gpu,
        (view, canvas, pixel_ratio): (&View, (u32, u32), f32),
        camera_depth: Option<Object>,
        (ground, sea, exaggeration): (impl FnMut(f64, f64) -> f64, impl Fn(f64, f64) -> f64, Option<f64>),
    ) {
        let Some(settings) = &self.settings else {
            return;
        };
        let frame = settings.frame(view, ground, (sea, exaggeration), pixel_ratio);
        let drawn = self
            .drawn
            .get_or_insert_with(|| Drawn::new(gpu, crate::visibility::viewshed::OBSERVERS));

        drawn.prepare(gpu, canvas, camera_depth, &frame.passes);
        self.outlines
            .prepare(gpu, &view.view_proj, canvas, frame.outline.as_slice());
        self.faces = frame.faces;
    }

    /// Why its targets could not be made, given once: nothing is then drawn
    pub fn refusal(&mut self) -> Option<String> {
        self.drawn.as_mut()?.refusal()
    }

    /// What the frame's walk draws before the frame (`SceneAnalyses::observer_depths`): each face of the observers'
    /// cubes, its view and the cube's layer its depth of the solid scene is drawn into
    #[must_use]
    pub fn observer_depths(&self) -> Vec<(&View, Target<'_>)> {
        let targets = self.drawn.iter().flat_map(Drawn::face_targets);

        self.faces.iter().flatten().zip(targets).collect()
    }

    /// Each observer's comparison, after its six faces (`SceneAnalyses::comparisons`)
    #[must_use]
    pub fn comparisons(&self) -> Lists<'_> {
        self.drawn.as_ref().map(Drawn::comparisons).unwrap_or_default()
    }

    /// The tint and the coverage volume over the frame (`SceneAnalyses::tints`)
    #[must_use]
    pub fn tints(&self) -> Lists<'_> {
        self.drawn.as_ref().map(Drawn::over).unwrap_or_default()
    }

    /// The cones' edges, drawn with the other outlines (`SceneAnalyses::outlines`); none without a viewshed
    #[must_use]
    pub fn outlines(&self) -> Lists<'_> {
        if self.settings.is_none() {
            return Vec::new();
        }

        vec![self.outlines.listed()]
    }
}
