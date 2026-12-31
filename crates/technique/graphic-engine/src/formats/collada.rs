//! COLLADA documents (`.dae`: `SketchUp`'s, Blender's, the BIM tools' exports) read into the meshes glTF's are read
//! into (`gltf::Mesh`): their meshes (triangles, polylists, polygons) where their scene's nodes put them, in metres
//! (the document's `unit`) and turned from the document's up axis to glTF's (y up), then through the caller's root
//! matrix; their materials' diffuse colors, transparencies and textures. Lights, cameras and animations are left
//! out, and with them the meshes a skin deforms (`instance_controller`), the strips and fans of triangles (`tristrips`,
//! `trifans`) and the polygons with holes (`ph`); normals too (the models are shaded by their faces).
//!
//! A document names its textures by paths (`image_paths`); the caller fetches them and gives their bytes to `decode`,
//! a material whose image is not given taking its color alone.
//!
//! - `xml`: the document read into a tree of elements

mod xml;

use self::xml::Tree;
use super::budget::{Budget, MAX_VALUES, VALUES_PER_PRIMITIVE, VALUES_PER_VERTEX};
use super::gltf::{Mesh, Primitive, bounds, center, relative};
use glam::{DMat4, DVec3, DVec4};
use std::collections::HashMap;
use std::hash::BuildHasher;
use std::rc::Rc;

/// The nodes walked below the scene at most: deeper ones (a node instancing itself) are left out
const MAX_DEPTH: usize = 64;
/// Values a document may ask for by byte of its text, beside `MAX_VALUES`: a corner takes two bytes at least (a digit
/// and a space) and gives nine values (its number, its index and up to two more of its fan, its vertex), so that a
/// document whose geometries are used once is always read, however large
const VALUES_PER_BYTE: usize = 5;

/// The paths of the images a COLLADA document uses (its `library_images`), as written in it (relative to the
/// document, most often), for the caller to fetch before `decode`
///
/// # Errors
///
/// Not XML
pub fn image_paths(document: &[u8]) -> Result<Vec<String>, String> {
    let tree = Tree::parse(document)?;
    let Some(library) = tree.child(0, "library_images") else {
        return Ok(Vec::new());
    };

    Ok(tree
        .children(library, "image")
        .filter_map(|image| image_path(&tree, image))
        .map(str::to_owned)
        .collect())
}

/// A COLLADA document read into a mesh: its scene walked from `root` (the caller's axes and place) times the document's
/// own unit and up axis turned to glTF's; `images`: the bytes of its textures by their path (`image_paths`), the
/// materials without theirs taking their color
///
/// # Errors
///
/// Not XML, not a COLLADA document, one without a mesh in its scene, or one whose nodes and geometries are used so many
/// times that they ask for too much (`budget`)
pub fn decode<S: BuildHasher>(
    document: &[u8],
    images: &HashMap<String, Vec<u8>, S>,
    root: &DMat4,
) -> Result<Mesh, String> {
    let tree = Tree::parse(document)?;

    if tree.elements[0].name != "COLLADA" {
        return Err("not a COLLADA document".to_owned());
    }

    let mut reading = Reading {
        tree: &tree,
        by_id: HashMap::new(),
        images,
        materials: HashMap::new(),
        colors: Vec::new(),
        image_of_material: Vec::new(),
        triangles: Vec::new(),
        sources: HashMap::new(),
        budget: Budget::new(
            document
                .len()
                .saturating_mul(VALUES_PER_BYTE)
                .saturating_add(MAX_VALUES),
            "COLLADA",
        ),
    };

    for at in 0..tree.elements.len() {
        if let Some(id) = tree.attribute(at, "id") {
            reading.by_id.entry(id).or_insert(at);
        }
    }

    let axes = document_axes(&tree);
    let scene = tree
        .child(0, "scene")
        .and_then(|scene| tree.child(scene, "instance_visual_scene"))
        .and_then(|instance| reading.reference(tree.attribute(instance, "url")))
        .or_else(|| {
            tree.child(0, "library_visual_scenes")
                .and_then(|library| tree.child(library, "visual_scene"))
        });

    if let Some(scene) = scene {
        for node in tree.children(scene, "node") {
            reading.add_node(node, &axes, 0)?;
        }
    }
    if reading.triangles.is_empty() {
        return Err("no mesh in the COLLADA document".to_owned());
    }

    Ok(reading.mesh(root))
}

/// The document's unit and up axis, as a matrix to glTF's axes (y up) in metres: `Z_UP`'s (x, y, z) is (x, z, -y),
/// `X_UP`'s (-y, x, z)
fn document_axes(tree: &Tree) -> DMat4 {
    let asset = tree.child(0, "asset");
    let metres = asset
        .and_then(|asset| tree.child(asset, "unit"))
        .and_then(|unit| tree.attribute(unit, "meter"))
        .and_then(|m| m.trim().parse::<f64>().ok())
        .filter(|m| *m != 0.0 && m.is_finite())
        .unwrap_or(1.0);
    let up = asset.and_then(|asset| tree.child_text(asset, "up_axis"));
    let axes = match up {
        Some("Z_UP") => DMat4::from_cols_array(&[1., 0., 0., 0., 0., 0., -1., 0., 0., 1., 0., 0., 0., 0., 0., 1.]),
        Some("X_UP") => DMat4::from_cols_array(&[0., 1., 0., 0., -1., 0., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.]),
        _ => DMat4::IDENTITY,
    };

    axes * DMat4::from_scale(DVec3::splat(metres))
}

/// The path of an image element (`init_from`'s text in COLLADA 1.4, its `ref` in 1.5); None if empty
fn image_path(tree: &Tree, image: usize) -> Option<&str> {
    let path = match tree.child(image, "init_from") {
        Some(from) => match tree.child_text(from, "ref") {
            Some(reference) => reference,
            None => tree.elements[from].text.trim(),
        },
        None => "",
    };

    (!path.is_empty()).then_some(path)
}

/// The corner counts of the polygons of a list of `len` indices, `stride` a corner, of a `triangles`, `polylist` or
/// `polygons` element (a `<p>` of `polygons` is one polygon)
fn corner_counts(tree: &Tree, part: usize, len: usize, stride: usize) -> Vec<f64> {
    match tree.elements[part].name.as_str() {
        "triangles" => {
            let count = tree
                .attribute(part, "count")
                .and_then(|c| c.trim().parse::<usize>().ok())
                .unwrap_or(0);

            vec![3.0; count.min(len / 3 / stride)]
        }
        "polylist" => numbers(tree, tree.child(part, "vcount")),
        _ => vec![len as f64 / stride as f64],
    }
}

/// A polygon's triangles, wound as it is: a fan from its first corner, or cut by earcut when it is concave (flattened
/// along the axis it faces most)
fn polygon_triangles(positions: &[DVec3], corners: &[u32]) -> Vec<[u32; 3]> {
    let fan = || {
        corners
            .windows(2)
            .skip(1)
            .map(|side| [corners[0], side[0], side[1]])
            .collect()
    };

    if corners.len() <= 3 {
        return if corners.len() == 3 { fan() } else { Vec::new() };
    }

    let points: Vec<DVec3> = corners.iter().map(|&at| positions[at as usize]).collect();
    let count = points.len();
    // Around its first corner: its facing (Newell's method)
    let facing: DVec3 = points
        .windows(2)
        .map(|side| (side[0] - points[0]).cross(side[1] - points[0]))
        .sum();
    let turns_back = (0..count).any(|k| {
        let (a, b, c) = (points[k], points[(k + 1) % count], points[(k + 2) % count]);

        (b - a).cross(c - b).dot(facing) < -1e-9 * facing.length_squared()
    });

    if !turns_back {
        return fan();
    }

    let size = facing.abs();
    let flat = points.iter().map(|&point| {
        let p = point - points[0];

        if size.x >= size.y && size.x >= size.z {
            [p.y, p.z]
        } else if size.y >= size.z {
            [p.z, p.x]
        } else {
            [p.x, p.y]
        }
    });
    let mut cut: Vec<u32> = Vec::new();

    earcut::Earcut::new().earcut(flat, &[], &mut cut);
    cut.as_chunks::<3>()
        .0
        .iter()
        .map(|&[a, b, c]| {
            let [pa, pb, pc] = [a, b, c].map(|k| points[k as usize]);
            let [a, b, c] = [a, b, c].map(|k| corners[k as usize]);

            if (pb - pa).cross(pc - pa).dot(facing) < 0.0 {
                [a, c, b]
            } else {
                [a, b, c]
            }
        })
        .collect()
}

/// The opacity a material's `transparent` color and `transparency` give (COLLADA 1.4.1, "Determining Transparency"), by
/// the color's `opaque`: its alpha times the transparency (`A_ONE`, the default), or what its luminance times the
/// transparency leaves (`RGB_ZERO`); 1.5's `A_ZERO` and `RGB_ONE` are their opposites. A `transparent` given by a
/// texture is not read: the transparency alone counts for `A_ONE`, opaque for the others
fn opacity(tree: &Tree, shading: usize) -> f64 {
    let transparency = tree
        .child(shading, "transparency")
        .and_then(|t| tree.child_text(t, "float"))
        .and_then(|f| f.trim().parse().ok())
        .filter(|t: &f64| t.is_finite())
        .unwrap_or(1.0);
    let Some(transparent) = tree.child(shading, "transparent") else {
        return transparency;
    };
    let color = numbers(tree, tree.child(transparent, "color"));
    let opaque = tree.attribute(transparent, "opaque").unwrap_or("A_ONE");
    let opacity = match (color.as_slice(), opaque) {
        (&[r, g, b, ..], "RGB_ZERO" | "RGB_ONE") => {
            let luminance = (0.212_671 * r + 0.715_160 * g + 0.072_169 * b) * transparency;

            if opaque == "RGB_ZERO" {
                1.0 - luminance
            } else {
                luminance
            }
        }
        (&[_, _, _, alpha, ..], "A_ZERO") => 1.0 - alpha * transparency,
        (&[_, _, _, alpha, ..], _) => alpha * transparency,
        (_, "A_ONE") => transparency,
        _ => 1.0,
    };

    if opacity.is_finite() {
        opacity.clamp(0.0, 1.0)
    } else {
        1.0
    }
}

/// The numbers of an element's text, separated by white space (one that is not a number is NaN)
fn numbers(tree: &Tree, element: Option<usize>) -> Vec<f64> {
    element.map_or_else(Vec::new, |e| {
        tree.elements[e]
            .text
            .split_ascii_whitespace()
            .map(|s| s.parse().unwrap_or(f64::NAN))
            .collect()
    })
}

/// A node's transform: its `matrix`, `translate`, `rotate` and `scale` children multiplied in their order; its
/// `lookat` and `skew` are not read
fn node_transform(tree: &Tree, node: usize) -> DMat4 {
    tree.elements[node]
        .children
        .iter()
        .fold(DMat4::IDENTITY, |matrix, &part| {
            let v = numbers(tree, Some(part));
            let [x, y, z, w] = std::array::from_fn(|k| v.get(k).copied().unwrap_or(0.0));

            match tree.elements[part].name.as_str() {
                // Row-major in COLLADA
                "matrix" if v.len() == 16 => matrix * DMat4::from_cols_slice(&v).transpose(),
                "translate" => matrix * DMat4::from_translation(DVec3::new(x, y, z)),
                "scale" => matrix * DMat4::from_scale(DVec3::new(x, y, z)),
                "rotate" => matrix * rotation(DVec3::new(x, y, z), w.to_radians()),
                _ => matrix,
            }
        })
}

/// A rotation of `angle` radians about `axis` (normalized here; a zero axis kept as it is, as COLLADA readers do)
fn rotation(axis: DVec3, angle: f64) -> DMat4 {
    let length = axis.length();
    let a = if length > 0.0 { axis / length } else { axis };
    let (s, c) = angle.sin_cos();
    let k = 1.0 - c;

    DMat4::from_cols(
        DVec4::new(c + a.x * a.x * k, a.y * a.x * k + a.z * s, a.z * a.x * k - a.y * s, 0.0),
        DVec4::new(a.x * a.y * k - a.z * s, c + a.y * a.y * k, a.z * a.y * k + a.x * s, 0.0),
        DVec4::new(a.x * a.z * k + a.y * s, a.y * a.z * k - a.x * s, c + a.z * a.z * k, 0.0),
        DVec4::W,
    )
}

/// A source's values, from its first vertex's, and the number of them per vertex
struct Source {
    values: Vec<f64>,
    stride: usize,
}

/// A triangle primitive being read: its world positions (glTF axes, metres), texture coordinates, triangles, material
struct Triangles {
    positions: Vec<DVec3>,
    uvs: Vec<f32>,
    indices: Vec<u32>,
    material: usize,
}

/// A document being read: its elements by id, its materials as read so far, its primitives
struct Reading<'a, S> {
    tree: &'a Tree,
    by_id: HashMap<&'a str, usize>,
    images: &'a HashMap<String, Vec<u8>, S>,
    /// Each material's place in `colors` by its id
    materials: HashMap<String, usize>,
    /// Each material's color (RGBA from 0 to 1, as the file gives it and the screen shows it)
    colors: Vec<[f32; 4]>,
    /// Each material's image path, if it has one and its bytes were given
    image_of_material: Vec<Option<&'a str>>,
    triangles: Vec<Triangles>,
    /// The sources read so far by their element: the parts of a geometry most often share them
    sources: HashMap<usize, Rc<Source>>,
    /// What its nodes and geometries may still ask for
    budget: Budget,
}

impl<S: BuildHasher> Reading<'_, S> {
    /// The element a reference `#id` points at
    fn reference(&self, url: Option<&str>) -> Option<usize> {
        self.by_id.get(url?.strip_prefix('#')?).copied()
    }

    /// A node and those under it, under `parent`'s transform
    fn add_node(&mut self, node: usize, parent: &DMat4, depth: usize) -> Result<(), String> {
        if depth > MAX_DEPTH {
            return Ok(());
        }

        let tree = self.tree;

        self.budget.spend(self.cost(node))?;

        let matrix = *parent * node_transform(tree, node);

        for &child in &tree.elements[node].children {
            match tree.elements[child].name.as_str() {
                "node" => self.add_node(child, &matrix, depth + 1)?,
                "instance_node" => {
                    if let Some(target) = self.reference(tree.attribute(child, "url")) {
                        self.add_node(target, &matrix, depth + 1)?;
                    }
                }
                "instance_geometry" => {
                    // The materials bound to the geometry's symbols
                    let binding: HashMap<&str, &str> = tree
                        .child(child, "bind_material")
                        .and_then(|bind| tree.child(bind, "technique_common"))
                        .map(|technique| {
                            tree.children(technique, "instance_material")
                                .map(|m| {
                                    let symbol = tree.attribute(m, "symbol").unwrap_or("");
                                    let target = tree.attribute(m, "target").unwrap_or("");

                                    (symbol, target.strip_prefix('#').unwrap_or(target))
                                })
                                .collect()
                        })
                        .unwrap_or_default();

                    if let Some(geometry) = self.reference(tree.attribute(child, "url")) {
                        self.add_geometry(geometry, &matrix, &binding)?;
                    }
                }
                _ => {}
            }
        }

        Ok(())
    }

    /// What reading a node or a geometry once costs, in values: its elements, and the numbers their texts may hold
    fn cost(&self, element: usize) -> usize {
        let children = &self.tree.elements[element].children;
        let texts: usize = children
            .iter()
            .map(|&child| self.tree.elements[child].text.len() / 2)
            .sum();

        1 + children.len() + texts
    }

    /// A source's values and stride; a `vertices` element's those of its POSITION input
    fn source(&mut self, url: Option<&str>) -> Option<Rc<Source>> {
        let tree = self.tree;
        let mut element = self.reference(url)?;

        if tree.elements[element].name == "vertices" {
            let position = tree
                .children(element, "input")
                .find(|&i| tree.attribute(i, "semantic") == Some("POSITION"))?;

            element = self.reference(tree.attribute(position, "source"))?;
        }

        if let Some(known) = self.sources.get(&element) {
            return Some(known.clone());
        }

        let accessor = tree
            .child(element, "technique_common")
            .and_then(|technique| tree.child(technique, "accessor"));
        let number = |name: &str| {
            tree.attribute(accessor?, name)
                .and_then(|text| text.trim().parse::<usize>().ok())
        };
        let mut values = numbers(tree, tree.child(element, "float_array"));

        // The values before the first vertex's, another input's
        values.drain(..number("offset").unwrap_or(0).min(values.len()));

        let source = Rc::new(Source {
            values,
            // The schema's default is 1: an accessor without a stride is taken as one of positions
            stride: number("stride").unwrap_or(3),
        });

        self.sources.insert(element, source.clone());

        Some(source)
    }

    /// The primitives of a geometry instanced under `matrix`, its materials bound by `binding`: each polygon fanned into
    /// triangles, each corner (a position and a texture coordinate) one vertex
    #[expect(
        clippy::too_many_lines,
        reason = "one pass over a part, from its inputs to its triangles"
    )]
    fn add_geometry(&mut self, geometry: usize, matrix: &DMat4, binding: &HashMap<&str, &str>) -> Result<(), String> {
        let tree = self.tree;
        let Some(mesh) = tree.child(geometry, "mesh") else {
            return Ok(());
        };
        let mirrored = matrix.determinant() < 0.0;

        self.budget.spend(self.cost(mesh))?;

        for &part in &tree.elements[mesh].children {
            let kind = tree.elements[part].name.as_str();

            if !matches!(kind, "triangles" | "polylist" | "polygons") {
                continue;
            }

            self.budget
                .spend(self.cost(part).saturating_add(VALUES_PER_PRIMITIVE))?;

            let inputs: Vec<usize> = tree.children(part, "input").collect();
            let offset = |input: usize| -> usize {
                tree.attribute(input, "offset")
                    .and_then(|o| o.trim().parse().ok())
                    .unwrap_or(0)
            };
            let stride = inputs.iter().map(|&i| offset(i).saturating_add(1)).max().unwrap_or(1);
            let input = |semantic: &str| {
                inputs
                    .iter()
                    .copied()
                    .find(|&i| tree.attribute(i, "semantic") == Some(semantic))
            };
            let Some(vertex) = input("VERTEX") else {
                continue;
            };
            let Some(positions) = self.source(tree.attribute(vertex, "source")) else {
                continue;
            };
            let texcoord = input("TEXCOORD");
            let uvs = texcoord.and_then(|t| self.source(tree.attribute(t, "source")));
            let (vertex_offset, texcoord_offset) = (offset(vertex), texcoord.map(offset));

            // The polygons' corners as index tuples, then each list's polygons' corner counts
            let lists: Vec<Vec<f64>> = if kind == "polygons" {
                tree.children(part, "p").map(|p| numbers(tree, Some(p))).collect()
            } else {
                vec![numbers(tree, tree.child(part, "p"))]
            };
            let material_name = tree.attribute(part, "material");
            let material = self.material(material_name.and_then(|m| binding.get(m).copied()).or(material_name));
            let mut out = Triangles {
                positions: Vec::new(),
                uvs: Vec::new(),
                indices: Vec::new(),
                material,
            };
            let mut corners: HashMap<(usize, Option<usize>), u32> = HashMap::new();
            let mut corner = |p: &[f64], at: usize| -> u32 {
                let index = |k: usize| {
                    at.checked_add(k)
                        .and_then(|at| p.get(at))
                        .map_or(0, |&i| if i >= 0.0 { i as usize } else { usize::MAX })
                };
                let v = index(vertex_offset);
                let t = texcoord_offset.map(index);

                *corners.entry((v, t)).or_insert_with(|| {
                    let value = |values: &[f64], k: usize| {
                        v.checked_mul(positions.stride)
                            .and_then(|start| values.get(start.checked_add(k)?))
                            .copied()
                            .unwrap_or(0.0)
                    };

                    out.positions.push(matrix.transform_point3(DVec3::new(
                        value(&positions.values, 0),
                        value(&positions.values, 1),
                        value(&positions.values, 2),
                    )));
                    if let Some(uvs) = &uvs {
                        let uv = |k: usize| {
                            t.and_then(|t| t.checked_mul(uvs.stride))
                                .and_then(|start| uvs.values.get(start.checked_add(k)?))
                                .copied()
                                .unwrap_or(0.0)
                        };

                        // glTF's v runs down the image
                        out.uvs.extend([uv(0) as f32, (1.0 - uv(1)) as f32]);
                    }

                    (out.positions.len() - 1) as u32
                })
            };
            // The polygons' corners as vertices, one after the other, and where each polygon ends among them
            let (mut vertices, mut ends) = (Vec::new(), Vec::new());

            for p in &lists {
                // Bounded by the corners there are (counts larger than the list are a malformed document's)
                let corners_in_list = p.len() / stride;
                let mut at = 0;

                for n in corner_counts(tree, part, p.len(), stride) {
                    if at >= corners_in_list {
                        break;
                    }

                    let count = if n.is_finite() && n > 0.0 { n as usize } else { 0 };
                    let end = at.saturating_add(count).min(corners_in_list);

                    vertices.extend((at..end).map(|k| corner(p, k * stride)));
                    ends.push(vertices.len());
                    at = end;
                }
            }

            let mut indices = Vec::new();
            let mut start = 0;

            for end in ends {
                for [a, b, c] in polygon_triangles(&out.positions, &vertices[start..end]) {
                    // A mirroring transform turns the faces inside out: wound back
                    indices.extend(if mirrored { [a, c, b] } else { [a, b, c] });
                }
                start = end;
            }
            out.indices = indices;
            self.budget.spend(
                out.indices
                    .len()
                    .saturating_add(out.positions.len().saturating_mul(VALUES_PER_VERTEX)),
            )?;
            if !out.indices.is_empty() {
                self.triangles.push(out);
            }
        }

        Ok(())
    }

    /// A material's place by its id, read from its effect the first time: its diffuse (or emission) color, its
    /// transparency, its texture (COLLADA 1.4's chain: sampler, surface, image, by the profile's params' sids)
    fn material(&mut self, id: Option<&str>) -> usize {
        let key = id.unwrap_or("");

        if let Some(&known) = self.materials.get(key) {
            return known;
        }

        let tree = self.tree;
        let effect = id
            .and_then(|id| self.by_id.get(id).copied())
            .and_then(|material| tree.child(material, "instance_effect"))
            .and_then(|instance| self.reference(tree.attribute(instance, "url")));
        let profile = effect.and_then(|effect| tree.child(effect, "profile_COMMON"));
        let shading = profile
            .and_then(|profile| tree.child(profile, "technique"))
            .and_then(|technique| {
                tree.elements[technique].children.iter().copied().find(|&c| {
                    matches!(
                        tree.elements[c].name.as_str(),
                        "phong" | "lambert" | "blinn" | "constant"
                    )
                })
            });
        let diffuse = shading.and_then(|s| tree.child(s, "diffuse").or_else(|| tree.child(s, "emission")));
        // The texture: its sampler's param, that sampler's surface's param, the surface's image (or the texture's
        // own name, an image's id, as some exporters write it)
        let param = |sid: Option<&str>| {
            profile.and_then(|profile| {
                tree.children(profile, "newparam")
                    .find(|&p| sid.is_some() && tree.attribute(p, "sid") == sid)
            })
        };
        let texture = diffuse
            .and_then(|d| tree.child(d, "texture"))
            .and_then(|t| tree.attribute(t, "texture"));
        let sampler = param(texture).and_then(|p| tree.child(p, "sampler2D"));
        let surface = param(sampler.and_then(|s| tree.child_text(s, "source"))).and_then(|p| tree.child(p, "surface"));
        let image_id = surface
            .and_then(|s| tree.child_text(s, "init_from"))
            .or(texture)
            .unwrap_or("")
            .trim();
        let path = self
            .by_id
            .get(image_id)
            .and_then(|&image| image_path(tree, image))
            .filter(|path| self.images.get(*path).is_some_and(|bytes| !bytes.is_empty()));
        let color = numbers(tree, diffuse.and_then(|d| tree.child(d, "color")));
        // A texture as it is; without one nor a color, isard's own light grey
        let plain = if path.is_some() { 1.0 } else { 0.8 };
        let [r, g, b, a] = std::array::from_fn(|k| color.get(k).copied().unwrap_or(if k < 3 { plain } else { 1.0 }));
        let opacity = a.min(shading.map_or(1.0, |shading| opacity(tree, shading)));
        let at = self.colors.len();

        self.colors.push([r as f32, g as f32, b as f32, opacity as f32]);
        self.image_of_material.push(path);
        self.materials.insert(key.to_owned(), at);

        at
    }

    /// The mesh of the primitives read, through `root`, relative to the center of their bounds; each image once
    fn mesh(self, root: &DMat4) -> Mesh {
        let world: Vec<Vec<DVec3>> = self
            .triangles
            .iter()
            .map(|t| t.positions.iter().map(|p| root.transform_point3(*p)).collect())
            .collect();
        let corners: Vec<DVec3> = world.iter().filter_map(|w| bounds(w)).flatten().collect();
        let anchor = center(&corners).unwrap_or_else(|| root.transform_point3(DVec3::ZERO));
        let mut paths: Vec<&str> = Vec::new();
        let primitives = self
            .triangles
            .into_iter()
            .zip(&world)
            .map(|(t, world)| {
                let path = self.image_of_material[t.material];
                let image = path.map(|path| {
                    paths.iter().position(|p| *p == path).unwrap_or_else(|| {
                        paths.push(path);
                        paths.len() - 1
                    })
                });
                let uvs = if image.is_some() && !t.uvs.is_empty() {
                    t.uvs
                } else {
                    vec![0.0; world.len() * 2]
                };

                Primitive {
                    positions: relative(world, anchor),
                    uvs: uvs.into(),
                    indices: t.indices.into(),
                    image,
                    wrap: Default::default(),
                    color: self.colors[t.material],
                    features: None,
                    skin: None,
                    morph: None,
                }
            })
            .collect();
        let images = paths
            .iter()
            .map(|path| {
                let bytes = &self.images[*path];

                (Rc::from(bytes.as_slice()), image_mime(bytes).to_owned())
            })
            .collect();

        Mesh {
            anchor,
            primitives,
            images,
            points: Vec::new(),
            splats: Vec::new(),
            rig: None,
            listed_features: 0,
        }
    }
}

/// The media type of an image's bytes, read from their first bytes rather than the path's extension (a document's
/// `.jpg` may hold a PNG): PNG, JPEG, GIF, WebP or BMP; empty for another, which the decoder then guesses
fn image_mime(bytes: &[u8]) -> &'static str {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [0xFF, 0xD8, 0xFF, ..] => "image/jpeg",
        [b'G', b'I', b'F', b'8', ..] => "image/gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        [b'B', b'M', ..] => "image/bmp",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::image_mime;

    #[test]
    fn an_image_media_type_is_read_from_its_bytes_not_its_path() {
        assert_eq!(image_mime(b"\x89PNG\r\n\x1a\n"), "image/png");
        assert_eq!(image_mime(&[0xFF, 0xD8, 0xFF, 0xE0]), "image/jpeg");
        assert_eq!(image_mime(b"GIF89a"), "image/gif");
        assert_eq!(image_mime(b"RIFF\0\0\0\0WEBPVP8 "), "image/webp");
        assert_eq!(image_mime(b"BM"), "image/bmp");
        assert_eq!(image_mime(b"<svg"), "");
        assert_eq!(image_mime(&[]), "");
    }
}
