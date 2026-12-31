//! The models of the things placed, made here rather than read from a file: a broadleaved tree and a conifer (each also
//! simplified, for far away), a street lamp, the street furniture. Low-poly and flat-shaded, each part in its color;
//! a model per kind, drawn once for all its instances (`city::models`). `map.addModels({ builtIn })` draws them, the
//! basemap's trees, lamps and furniture as `addTrees`.

use super::furniture::Kind;
use glam::DVec3;
use isard_graphic_engine::formats::gltf::{Mesh, Primitive, relative, y_up_to_z_up};
use isard_graphic_engine::scene::solids::Solid;

/// A color as the screen shows it: sRGB-encoded RGBA, from 0 to 1
pub type Color = [f32; 4];

/// Metres from a street lamp's foot to its head: the part lit at night (`ModelLayer.setGlow`)
pub const LAMP_HEAD: f64 = 4.6;

/// The color of a street lamp's light at night by default (CSS): a warm white
pub const LAMP_LIGHT: &str = "#ffd9a0";

/// A broadleaved tree's height (metres): a tree's height from its data scales its model by it (`addTrees`)
pub const BROADLEAVED_METRES: f64 = 10.2;
/// A conifer's height (metres)
pub const CONIFER_METRES: f64 = 11.0;

/// Sides of a tree's trunk and crown near the view; of its crown far away (a pyramid), and of its trunk there
const SIDES: u32 = 7;
const FAR_SIDES: u32 = 4;
const FAR_TRUNK_SIDES: u32 = 3;

/// A model isard makes
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltInModel {
    /// A tree; far away, a few faces (some 30 triangles instead of 100)
    Tree {
        /// A conifer, else a broadleaved tree
        conifer: bool,
        /// Simplified for far away
        far: bool,
    },
    /// A street lamp, some 5 metres high
    Lamp,
    /// A piece of street furniture
    Furniture(Kind),
}

/// A tree's colors in place of its default ones: its trunk's, its crown's
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TreeColors {
    /// Its trunk's
    pub trunk: Option<Color>,
    /// Its crown's
    pub crown: Option<Color>,
}

/// Paris's dark green cast iron, steel, wood, glass, posters, La Poste's yellow
const GREEN: Color = [0.03, 0.08, 0.05, 1.0];
const STEEL: Color = [0.32, 0.33, 0.34, 1.0];
const WOOD: Color = [0.36, 0.2, 0.09, 1.0];
const GLASS: Color = [0.55, 0.7, 0.75, 0.35];
const POSTER: Color = [0.85, 0.82, 0.72, 1.0];
const YELLOW: Color = [0.95, 0.7, 0.02, 1.0];
/// A street lamp's pole and head
const POLE: Color = [0.04, 0.07, 0.05, 1.0];
const HEAD: Color = [0.55, 0.52, 0.42, 1.0];

impl BuiltInModel {
    /// The model of its name: `broadleaved`, `conifer` (`-far` for their simplified ones), `lamp`, `shelter`, `bin`,
    /// `postbox`, `fountain`, `rack`, `bench`
    #[must_use]
    pub fn of(name: &str) -> Option<Self> {
        let tree = |conifer, far| Some(Self::Tree { conifer, far });

        match name {
            "broadleaved" => tree(false, false),
            "conifer" => tree(true, false),
            "broadleaved-far" => tree(false, true),
            "conifer-far" => tree(true, true),
            "lamp" => Some(Self::Lamp),
            "shelter" => Some(Self::Furniture(Kind::Shelter)),
            "bin" => Some(Self::Furniture(Kind::Bin)),
            "postbox" => Some(Self::Furniture(Kind::Postbox)),
            "fountain" => Some(Self::Furniture(Kind::Fountain)),
            "rack" => Some(Self::Furniture(Kind::Rack)),
            "bench" => Some(Self::Furniture(Kind::Bench)),
            _ => None,
        }
    }

    /// Its parts and their colors, in glTF's axes (y up, its front +z), standing on its origin; a tree's `colors`
    /// in place of its default ones (a brown trunk, a green crown, darker on a conifer)
    #[must_use]
    pub fn parts(self, colors: TreeColors) -> Vec<(Solid, Color)> {
        match self {
            Self::Tree { conifer, far } => {
                let trunk = colors.trunk.unwrap_or([0.2, 0.12, 0.07, 1.0]);
                let crown = colors.crown.unwrap_or(if conifer {
                    [0.05, 0.16, 0.08, 1.0]
                } else {
                    [0.12, 0.27, 0.08, 1.0]
                });
                let [stem, top] = tree(conifer, far);

                vec![(stem, trunk), (top, crown)]
            }
            Self::Lamp => vec![
                (Solid::revolved(&[[0.0, 0.14], [0.6, 0.1], [LAMP_HEAD, 0.06]], 5), POLE),
                (
                    Solid::revolved(&[[LAMP_HEAD, 0.12], [4.95, 0.32], [5.25, 0.26], [5.45, 0.0]], 6),
                    HEAD,
                ),
            ],
            Self::Furniture(kind) => furniture(kind),
        }
    }

    /// Its mesh, as a glTF of its parts would be decoded (`city::models::file::decode`): turned z up, about the
    /// center of its bounds; flat-shaded by the renderer, its triangles not sharing their corners
    #[must_use]
    pub fn mesh(self, colors: TreeColors) -> Mesh {
        let root = y_up_to_z_up();
        let parts: Vec<(Vec<DVec3>, Color)> = self
            .parts(colors)
            .into_iter()
            .map(|(solid, color)| {
                let corners = solid.triangles.iter().flatten();

                (corners.map(|&p| root.transform_point3(DVec3::from(p))).collect(), color)
            })
            .collect();
        let (min, max) = parts.iter().flat_map(|(corners, _)| corners).fold(
            (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY)),
            |(min, max), &p| (min.min(p), max.max(p)),
        );
        let anchor = (min + max) / 2.0;
        let primitives = parts
            .into_iter()
            .map(|(corners, color)| Primitive {
                positions: relative(&corners, anchor),
                uvs: vec![0.0; corners.len() * 2].into(),
                indices: (0..corners.len() as u32).collect(),
                image: None,
                wrap: Default::default(),
                color,
                features: None,
                skin: None,
                morph: None,
            })
            .collect();

        Mesh {
            anchor,
            primitives,
            images: Vec::new(),
            points: Vec::new(),
            splats: Vec::new(),
            rig: None,
            listed_features: 0,
        }
    }
}

/// A tree's trunk and crown: a broadleaved one's rounded crown, a conifer's three cones; far away, a pyramid each
fn tree(conifer: bool, far: bool) -> [Solid; 2] {
    match (conifer, far) {
        (false, false) => [
            Solid::revolved(&[[0.0, 0.28], [3.2, 0.2]], SIDES),
            Solid::revolved(
                &[
                    [2.4, 0.6],
                    [3.6, 2.4],
                    [5.6, 2.9],
                    [7.8, 2.3],
                    [9.4, 1.1],
                    [BROADLEAVED_METRES, 0.0],
                ],
                SIDES,
            ),
        ],
        (false, true) => [
            Solid::revolved(&[[0.0, 0.3], [3.0, 0.22]], FAR_TRUNK_SIDES),
            Solid::revolved(&[[2.4, 0.8], [5.6, 2.9], [BROADLEAVED_METRES, 0.0]], FAR_SIDES),
        ],
        (true, false) => {
            let cone = |base, radius, top| Solid::revolved(&[[base, radius], [top, 0.0]], SIDES);

            [
                Solid::revolved(&[[0.0, 0.24], [2.0, 0.18]], SIDES),
                Solid::joined([cone(1.4, 2.4, 5.4), cone(3.6, 1.9, 8.0), cone(6.0, 1.3, CONIFER_METRES)]),
            ]
        }
        (true, true) => [
            Solid::revolved(&[[0.0, 0.24], [2.0, 0.18]], FAR_TRUNK_SIDES),
            Solid::revolved(&[[1.4, 2.3], [CONIFER_METRES, 0.0]], FAR_SIDES),
        ],
    }
}

/// A piece of street furniture's parts, open or facing toward its front (+z): the street
fn furniture(kind: Kind) -> Vec<(Solid, Color)> {
    let cuboid = |x0, y0, z0, x1, y1, z1| Solid::cuboid([x0, y0, z0], [x1, y1, z1]);

    match kind {
        // 3.6 metres wide, 2.5 high: a back and a side of glass in a steel frame, a roof, an advert at one end
        Kind::Shelter => {
            let [w, d, h] = [1.8, 0.7, 2.5];
            let frame = Solid::joined([
                cuboid(-w, 0.0, -d, -w + 0.08, h, -d + 0.08),
                cuboid(w - 0.08, 0.0, -d, w, h, -d + 0.08),
                cuboid(-w, 0.0, d - 0.08, -w + 0.08, h, d),
                cuboid(w - 0.08, 0.0, d - 0.08, w, h, d),
                cuboid(-w - 0.1, h, -d - 0.1, w + 0.1, h + 0.12, d + 0.25),
            ]);
            let glass = Solid::joined([
                cuboid(-w, 0.15, -d, w, h - 0.1, -d + 0.03),
                cuboid(-w, 0.15, -d, -w + 0.03, h - 0.1, d - 0.1),
            ]);
            let advert = cuboid(w - 0.12, 0.3, -d + 0.1, w - 0.04, 2.1, d - 0.1);
            let seat = cuboid(-0.9, 0.42, -d + 0.05, 0.9, 0.48, -d + 0.4);

            vec![(frame, STEEL), (glass, GLASS), (advert, POSTER), (seat, STEEL)]
        }
        // Paris's, about a metre high: a green hoop on a post
        Kind::Bin => vec![
            (cuboid(-0.04, 0.0, -0.32, 0.04, 1.05, -0.24), GREEN),
            (
                Solid::revolved(&[[0.35, 0.0], [0.38, 0.2], [0.95, 0.24], [0.98, 0.25]], 8),
                GREEN,
            ),
        ],
        // La Poste's, 1.3 metres high: a yellow box on a foot
        Kind::Postbox => vec![
            (cuboid(-0.08, 0.0, -0.08, 0.08, 0.6, 0.08), STEEL),
            (cuboid(-0.25, 0.6, -0.18, 0.25, 1.3, 0.18), YELLOW),
        ],
        // A Wallace fountain, 2.7 metres high: a base, a column (its four caryatids), a dome
        Kind::Fountain => {
            let rings = [
                [0.0, 0.42],
                [0.35, 0.36],
                [0.5, 0.22],
                [1.9, 0.22],
                [2.05, 0.38],
                [2.3, 0.34],
                [2.55, 0.18],
                [2.75, 0.0],
            ];

            vec![(Solid::revolved(&rings, 8), GREEN)]
        }
        // Three steel hoops a metre apart, 0.8 metres high, across the front
        Kind::Rack => {
            let hoops = [-1.0, 0.0, 1.0].into_iter().flat_map(|k: f64| {
                [
                    cuboid(k - 0.03, 0.0, -0.38, k + 0.03, 0.8, -0.32),
                    cuboid(k - 0.03, 0.0, 0.32, k + 0.03, 0.8, 0.38),
                    cuboid(k - 0.03, 0.74, -0.38, k + 0.03, 0.8, 0.38),
                ]
            });

            vec![(Solid::joined(hoops), STEEL)]
        }
        // 1.8 metres wide: a wooden seat and back on dark green feet
        Kind::Bench => vec![
            (
                Solid::joined([
                    cuboid(-0.85, 0.0, -0.25, -0.75, 0.45, 0.2),
                    cuboid(0.75, 0.0, -0.25, 0.85, 0.45, 0.2),
                ]),
                GREEN,
            ),
            (
                Solid::joined([
                    cuboid(-0.9, 0.42, -0.25, 0.9, 0.48, 0.22),
                    cuboid(-0.9, 0.5, -0.3, 0.9, 0.85, -0.25),
                ]),
                WOOD,
            ),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tree_stands_on_its_foot_as_high_as_said() {
        let mesh = BuiltInModel::Tree {
            conifer: true,
            far: false,
        }
        .mesh(TreeColors::default());
        let heights = mesh.primitives.iter().flat_map(|p| {
            p.positions
                .as_chunks::<3>()
                .0
                .iter()
                .map(|q| mesh.anchor.z + f64::from(q[2]))
        });
        let (low, high) = heights.fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), z| (l.min(z), h.max(z)));

        assert!(low.abs() < 1e-6 && (high - CONIFER_METRES).abs() < 1e-5, "{low} {high}");
        assert_eq!(mesh.primitives.len(), 2);
    }

    #[test]
    fn far_trees_have_fewer_triangles() {
        let triangles = |far| {
            let mesh = BuiltInModel::Tree { conifer: false, far }.mesh(TreeColors::default());

            mesh.primitives.iter().map(|p| p.indices.len() / 3).sum::<usize>()
        };

        assert!(triangles(true) * 3 < triangles(false));
    }

    #[test]
    fn every_name_is_a_model() {
        let names = [
            "broadleaved",
            "conifer-far",
            "lamp",
            "shelter",
            "bin",
            "postbox",
            "fountain",
            "rack",
            "bench",
        ];

        assert!(names.iter().all(|name| BuiltInModel::of(name).is_some()));
        assert_eq!(BuiltInModel::of("oak"), None);
    }
}
