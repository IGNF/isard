//! What a point cloud gives the graphic engine to draw (`renderer::points`): its look (the colors and sizes of its
//! style, the ranges of its files), the nodes the streaming draws placed from the view, their points sized by the
//! level of the nodes drawn under them (`renderer::points::size_level`), Eye-Dome Lighting when the style asks for it

use super::{NodePoints, PointCloudLayer};
use isard_graphic_engine::renderer::edl::{DepthRange, Shading};
use isard_graphic_engine::renderer::points::{PointLook, PointNode, PointsFrame, size_level};
use isard_map::camera::View;
use std::collections::HashSet;

impl PointCloudLayer {
    /// The look of the style (`PointStyle::look`): by RGB when the files have colors, the range of its ramp the
    /// altitudes of the files open, lowest to highest, or the first node's intensities
    fn look(&self) -> PointLook {
        let clouds = || self.clouds.iter().flatten();
        let altitudes = clouds()
            .map(|cloud| {
                let vertical = cloud.crs.units.vertical;

                cloud.altitudes.map(|z| z * vertical)
            })
            .reduce(|[low, high], [min, max]| [low.min(min), high.max(max)]);

        self.style.look(
            clouds().next().is_some_and(|cloud| cloud.colors),
            altitudes,
            self.auto_intensity,
        )
    }

    /// The nodes drawn, placed from `view` (`place_node`), their points sized by the level of the nodes drawn under
    /// them
    fn nodes(&self, view: &View) -> Vec<PointNode> {
        let Some(source) = &self.source else {
            return Vec::new();
        };
        let tree = self.streaming.tree();
        let drawn: HashSet<u32> = self.drawn.iter().copied().collect();
        let is_drawn = |node: u32| drawn.contains(&node);

        self.drawn
            .iter()
            .filter_map(|&node| {
                let points = self.streaming.content(node)?;
                let level = size_level(tree, node, &is_drawn);
                let spacing = source.spacing(tree.key(node), level)?;

                Some(place_node(view, points, spacing, node))
            })
            .collect()
    }

    /// The frame's draws written, with EDL when the style asks for it (strength, radius in CSS pixels)
    pub(super) fn prepare_nodes(&mut self, frame: &crate::Frame<'_>) {
        let look = self.look();
        let nodes = self.nodes(frame.view);
        let (strength, radius) = self.style.edl;
        let shading = (strength > 0.0).then_some(Shading {
            strength,
            radius_px: radius * frame.pixel_ratio,
        });
        let points_frame = PointsFrame {
            size: frame.camera.size,
            pixel_ratio: frame.pixel_ratio,
            canvas: frame.canvas,
            depth: DepthRange {
                near: frame.view.near,
                far: frame.view.far,
                orthographic: frame.view.orthographic,
            },
        };

        self.draws.prepare((frame.gpu, &points_frame), &look, &nodes, shading);
        if let Some(error) = self.draws.refusal() {
            self.host.warn(&format!(
                "isard: a point cloud drawn without its Eye-Dome Lighting: {error}"
            ));
        }
    }
}

/// A spacing of points (metres, at the latitude `lat`) as the shader takes it: it divides it by the point's clip w,
/// its distance, to size the point in CSS pixels. Through parallel rays w is 1, every point at the scale of the center
fn spacing_for_shader(view: &View, spacing: f64, lat: f64) -> f64 {
    let scaled_at = if view.orthographic { 1.0 } else { view.center_distance };

    spacing * view.pixels_per_metre(lat) * scaled_at
}

/// A node drawn from `view`: its points' anchor (ECEF), the vertical there and the anchor's altitude; the spacing of its
/// points (metres) at the level they are sized at and the latitude of its center; its node in the tree
fn place_node(view: &View, node: &NodePoints, (spacing, lat): (f64, f64), key: u32) -> PointNode {
    let local = view.ecef_matrix(node.anchor.position);

    PointNode {
        to_clip: view.view_proj * local,
        local,
        up: node.anchor.up,
        base: node.anchor.base,
        spacing: spacing_for_shader(view, spacing, lat),
        node: key,
        count: node.points.count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_map::camera::Camera;

    #[test]
    fn points_at_the_center_are_as_large_through_parallel_rays_as_in_perspective() {
        let mut camera = Camera::new(3.06, 50.63, 18.0);

        camera.width = 1280.0;
        camera.height = 800.0;

        let size = |view: &View| {
            // The shader's division, by the clip w of the center of the view
            let w = view.view_proj.w_axis.w;

            spacing_for_shader(view, 0.5, 50.63) / w
        };
        let perspective = size(&camera.view());

        camera.orthographic = true;

        let parallel = size(&camera.view());

        assert!(
            (parallel - perspective).abs() < 1e-6 * perspective,
            "{parallel}, {perspective}"
        );
    }
}
