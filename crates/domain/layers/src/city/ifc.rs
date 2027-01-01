//! IFC models (the BIM tools' format: Revit, `ArchiCAD`, Tekla, Allplan, Bonsai…) as a model layer shows them
//! (`addModels({ format: 'ifc' })`): what the file says besides its geometry, read here from its STEP text (`step`),
//! and its geometry, meshed by web-ifc (`ThatOpen`, MPL-2.0) on the web and handed over as plain triangles (`Part`).
//!
//! - `Document`: the file kept open, its `model` (its storeys from the lowest up, the elements outside any in one of
//!   their own first, "Site"; its elements, the products of its spatial structure, in the order web-ifc's
//!   `getSpatialStructure` walks them; what places it, `Placing`) read at once, an element's attributes and property
//!   and quantity sets (`properties`) when asked;
//! - `place`: where its origin stands, by its map conversion in a projected CRS (`isard-geodesy`), else by its site's
//!   latitude and longitude turned by its true north;
//! - `mesh`: the triangles of its elements, a primitive per storey and color, each vertex its element's number.
//!
//! Its geometry has no reader here (web-ifc meshes it on the web): natively an IFC model is refused, said by the layer.

mod step;

use glam::{DMat4, DVec2, DVec3};
use isard_data::features::PropertyValue;
use isard_geodesy::body::Body;
use isard_geodesy::crs::Crs;
use isard_graphic_engine::formats::gltf::{self, Mesh, Primitive};
use std::collections::HashMap;
use std::rc::Rc;
use step::{Entity, File, Value};

/// The classes of products of each IFC schema and their attributes after the seven every product has (`GlobalId`,
/// `OwnerHistory`, `Name`, `Description`, `ObjectType`, `ObjectPlacement`, `Representation`), as web-ifc 0.0.78's
/// schema names them (written by `scripts/dev/ifc-products.ts`)
const PRODUCTS: &str = include_str!("../../data/ifc/products.txt");

/// The attributes every product starts with
const PRODUCT_ATTRIBUTES: [&str; 7] = [
    "GlobalId",
    "OwnerHistory",
    "Name",
    "Description",
    "ObjectType",
    "ObjectPlacement",
    "Representation",
];

/// The containers of the spatial structure, and the products no element draws: none of them is an element
const SPATIAL: [&str; 16] = [
    "IFCPROJECT",
    "IFCBUILDING",
    "IFCBUILDINGSTOREY",
    // IFC4X3's works and their parts
    "IFCFACILITY",
    "IFCBRIDGE",
    "IFCMARINEFACILITY",
    "IFCRAILWAY",
    "IFCROAD",
    "IFCFACILITYPART",
    "IFCFACILITYPARTCOMMON",
    "IFCBRIDGEPART",
    "IFCMARINEPART",
    "IFCRAILWAYPART",
    "IFCROADPART",
    "IFCSPACE",
    "IFCOPENINGELEMENT",
];

/// A storey of the model and its elements
#[derive(Clone, Debug, PartialEq)]
pub struct Storey {
    /// Its number in the file; None for the elements outside any storey ("Site")
    pub id: Option<u32>,
    /// Its name (`IfcBuildingStorey.Name`)
    pub name: String,
    /// Metres above the model's origin
    pub elevation: f64,
    /// Its elements, their indices in `Model::elements`
    pub elements: Vec<u32>,
}

/// An element of the model (a wall, a slab, a window…): the feature of its vertices is its index in `Model::elements`
#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    /// Its number in the file
    pub id: u32,
    /// Its IFC class (`IfcWall`, `IfcSlab`…)
    pub class: String,
    /// Its name (`Name`)
    pub name: String,
    /// Its storey's index in `Model::storeys`
    pub storey: u32,
}

/// An element's properties: its attributes (`"Attributes"`), then each of its property and quantity sets, by name, in
/// the file's order
pub type Properties = Vec<(String, Vec<(String, PropertyValue)>)>;

/// What places a model, as its file says: its length unit, its map conversion and its CRS, its site's position, its
/// true north; and web-ifc's shift of its geometry
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Placing {
    /// The shift web-ifc made to bring the geometry near the origin: metres, in its y-up frame
    pub shift: [f64; 3],
    /// Metres per length unit of the project
    pub unit: f64,
    /// Its map conversion: eastings, northings, orthogonal height, x axis' abscissa and ordinate, scale (the map's
    /// metres in a length unit of the project)
    pub map: Option<[f64; 6]>,
    /// The name of its map conversion's CRS (`EPSG:32760`)
    pub crs: Option<String>,
    /// Its site's longitude, latitude (degrees) and elevation (metres)
    pub site: Option<[f64; 3]>,
    /// Where that longitude, latitude and elevation are in the file's frame (metres): its site's placement
    pub site_origin: [f64; 3],
    /// Its true north in its plan
    pub north: Option<[f64; 2]>,
}

/// How a model's place is known
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlacedBy {
    /// Its map conversion: exact
    Map,
    /// Its site's latitude and longitude
    Site,
}

/// Where a model's origin stands
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// Degrees
    pub lon_lat: DVec2,
    /// Metres above the sea
    pub elevation: f64,
    /// Degrees clockwise from the north of the model's north: its instance's heading
    pub heading: f64,
    /// How it is known
    pub by: PlacedBy,
}

/// An IFC model as its file says, its geometry and its elements' properties aside (`Document::properties`)
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    /// From the lowest up, the elements outside any storey in one of their own first
    pub storeys: Vec<Storey>,
    /// The products of its spatial structure, the features of its mesh
    pub elements: Vec<Element>,
    /// What places it, web-ifc's shift still 0
    pub placing: Placing,
}

/// An IFC file kept open: its instances indexed, read when asked (its model, an element's properties); its product
/// classes for its schema, and which property sets each instance has
pub struct Document {
    file: File,
    /// By class in capitals: its name as IFC writes it, its attributes after the seven of every product
    products: HashMap<String, (&'static str, Vec<&'static str>)>,
    /// By instance: the property and quantity sets defining it, in the file's order
    sets: HashMap<u32, Vec<u32>>,
    /// By instance: its type (`IfcRelDefinesByType`), whose sets are its own but for what it says otherwise
    types: HashMap<u32, u32>,
}

impl Document {
    /// The document of an IFC file's bytes
    ///
    /// # Errors
    ///
    /// Not a STEP file
    pub fn read(bytes: &[u8]) -> Result<Self, String> {
        let file = File::read(String::from_utf8_lossy(bytes).into_owned())?;
        let schema = match file.schema.as_str() {
            "IFC2X3" => "[IFC2X3]",
            s if s.starts_with("IFC4X3") => "[IFC4X3]",
            _ => "[IFC4]",
        };
        let products = PRODUCTS
            .lines()
            .skip_while(|line| *line != schema)
            .skip(1)
            .take_while(|line| !line.starts_with('['))
            .filter_map(|line| {
                let mut words = line.split(' ');
                let name = words.next()?;

                Some((name.to_uppercase(), (name, words.collect())))
            })
            .collect();
        let mut sets: HashMap<u32, Vec<u32>> = HashMap::new();

        for rel in file.ids("IFCRELDEFINESBYPROPERTIES").filter_map(|id| file.entity(id)) {
            // IFC4X3 lets a relation give several sets
            let definitions = match rel.get(5) {
                Value::List(items) => items.iter().filter_map(Value::reference).collect(),
                one => one.reference().into_iter().collect::<Vec<_>>(),
            };

            for object in rel.get(4).items().iter().filter_map(Value::reference) {
                sets.entry(object).or_default().extend(&definitions);
            }
        }

        let mut types = HashMap::new();

        for rel in file.ids("IFCRELDEFINESBYTYPE").filter_map(|id| file.entity(id)) {
            let Some(of_type) = rel.get(5).reference() else {
                continue;
            };

            types.extend(
                rel.get(4)
                    .items()
                    .iter()
                    .filter_map(Value::reference)
                    .map(|o| (o, of_type)),
            );
        }

        Ok(Self {
            file,
            products,
            sets,
            types,
        })
    }

    /// Its model: its storeys, its elements, what places it
    ///
    /// # Errors
    ///
    /// A file without an `IfcProject`
    pub fn model(&self) -> Result<Model, String> {
        let unit = self.unit();
        let (storeys, elements) = self.structure(unit)?;

        Ok(Model {
            storeys,
            elements,
            placing: self.placing(unit),
        })
    }

    /// Metres per length unit of the project: its length unit's prefix (`MILLI`), or a conversion-based unit's factor
    /// (the foot); 1 without
    fn unit(&self) -> f64 {
        let file = &self.file;
        let project = file.ids("IFCPROJECT").next().and_then(|id| file.entity(id));
        let units = project.and_then(|p| file.follow(p.get(8))).map(|a| a.get(0).clone());

        for unit in units.iter().flat_map(Value::items).filter_map(|u| file.follow(u)) {
            if unit.get(1) != &Value::Enum("LENGTHUNIT".to_owned()) {
                continue;
            }
            if let Some(metres) = self.metres_of(&unit) {
                return metres;
            }
        }

        1.0
    }

    /// Metres of a length unit; none for a conversion-based one without a size
    fn metres_of(&self, unit: &Entity) -> Option<f64> {
        if unit.class == "IFCSIUNIT" {
            return Some(prefix(unit.get(2)));
        }

        // A conversion-based unit: its factor, in metres when its unit is
        let factor = self.file.follow(unit.get(3))?;
        // One that is no size (0, negative) is not taken: what is placed by it would stand nowhere
        let value = factor.get(0).number().filter(|v| v.is_finite() && *v > 0.0)?;

        Some(value * self.file.follow(factor.get(1)).map_or(1.0, |unit| prefix(unit.get(2))))
    }

    /// Its storeys and elements: the products of its spatial structure, walked from its project through what each
    /// aggregates then what each contains, as web-ifc does; then the storeys holding elements from the lowest up, those
    /// outside any in one of their own first ("Site", at the lowest one's elevation)
    fn structure(&self, unit: f64) -> Result<(Vec<Storey>, Vec<Element>), String> {
        let file = &self.file;
        let project = file
            .ids("IFCPROJECT")
            .next()
            .ok_or("an IFC file without an IfcProject")?;
        let mut children: HashMap<u32, Vec<u32>> = HashMap::new();

        // What each aggregates (relating 4, related 5), then what each contains (related 4, relating 5)
        for (class, relating, related) in [("IFCRELAGGREGATES", 4, 5), ("IFCRELCONTAINEDINSPATIALSTRUCTURE", 5, 4)] {
            for rel in file.ids(class).filter_map(|id| file.entity(id)) {
                if let Some(parent) = rel.get(relating).reference() {
                    children
                        .entry(parent)
                        .or_default()
                        .extend(rel.get(related).items().iter().filter_map(Value::reference));
                }
            }
        }

        // Each product and the storey it is in (none outside any), in the walk's order
        let mut found: Vec<(Entity, u32, Option<u32>)> = Vec::new();
        let mut stack = vec![(project, None)];
        let mut seen = std::collections::HashSet::new();

        while let Some((id, storey)) = stack.pop() {
            if !seen.insert(id) {
                continue;
            }

            let Some(entity) = file.entity(id) else {
                continue;
            };
            let here = if entity.class == "IFCBUILDINGSTOREY" {
                Some(id)
            } else {
                storey
            };
            // The site is an element when it has a shape (its terrain)
            let drawn = entity.class != "IFCSITE" || entity.get(6) != &Value::Null;

            for &child in children.get(&id).into_iter().flatten().rev() {
                stack.push((child, here));
            }
            if drawn && !SPATIAL.contains(&entity.class.as_str()) {
                found.push((entity, id, here));
            }
        }

        let mut storeys: Vec<Storey> = file
            .ids("IFCBUILDINGSTOREY")
            .filter(|id| found.iter().any(|(_, _, storey)| *storey == Some(*id)))
            .filter_map(|id| file.entity(id).map(|e| (id, e)))
            .map(|(id, e)| Storey {
                id: Some(id),
                name: e.get(2).text().unwrap_or_default().to_owned(),
                elevation: e.get(9).number().unwrap_or(0.0) * unit,
                elements: Vec::new(),
            })
            .collect();

        storeys.sort_by(|a, b| a.elevation.total_cmp(&b.elevation));
        if found.iter().any(|(_, _, storey)| storey.is_none()) {
            let elevation = storeys.first().map_or(0.0, |s| s.elevation);

            storeys.insert(
                0,
                Storey {
                    id: None,
                    name: "Site".to_owned(),
                    elevation,
                    elements: Vec::new(),
                },
            );
        }

        let elements = found
            .into_iter()
            .zip(0_u32..)
            .map(|((entity, id, storey), index)| {
                let storey = storeys.iter().position(|s| s.id == storey).unwrap_or(0);

                storeys[storey].elements.push(index);

                Element {
                    id,
                    class: self.class_name(&entity.class),
                    name: entity.get(2).text().unwrap_or_default().to_owned(),
                    storey: u32::try_from(storey).unwrap_or(0),
                }
            })
            .collect();

        Ok((storeys, elements))
    }

    /// A class's name as IFC writes it (`IfcWallStandardCase`); the capitals of the file for one its schema does not
    /// list
    fn class_name(&self, class: &str) -> String {
        self.products
            .get(class)
            .map_or_else(|| class.to_owned(), |(name, _)| (*name).to_owned())
    }

    /// The properties of the element numbered `id` in the file: its attributes that are values (not references, nor
    /// lists), then each property set's single values and each quantity set's quantities, by name: its type's
    /// (`IfcRelDefinesByType`), then its own, which replace those of the same names. A property of another kind (bounded,
    /// enumerated, a list, a table) is there without its value (null); none for a number the file does not have
    #[must_use]
    pub fn properties(&self, id: u32) -> Properties {
        let file = &self.file;
        let Some(element) = file.entity(id) else {
            return Vec::new();
        };
        let extra = self
            .products
            .get(&element.class)
            .map(|(_, names)| names.as_slice())
            .unwrap_or_default();
        let attributes = PRODUCT_ATTRIBUTES
            .iter()
            .chain(extra)
            .zip(&element.attributes)
            .filter_map(|(name, value)| scalar(value).map(|v| ((*name).to_owned(), v)))
            .collect();
        let mut properties: Properties = vec![("Attributes".to_owned(), attributes)];

        let of_type = self.types.get(&id).and_then(|&id| file.entity(id));
        let type_sets = of_type
            .iter()
            .flat_map(|of_type| of_type.get(5).items())
            .filter_map(Value::reference);

        for set_id in type_sets.chain(self.sets.get(&id).into_iter().flatten().copied()) {
            let Some(set) = file.entity(set_id) else {
                continue;
            };
            let members = match set.class.as_str() {
                "IFCPROPERTYSET" => set.get(4).items(),
                "IFCELEMENTQUANTITY" => set.get(5).items(),
                _ => &[],
            };
            let name = set.get(2).text().map_or_else(|| format!("Set {set_id}"), str::to_owned);
            let at = properties
                .iter()
                .position(|(known, _)| *known == name)
                .unwrap_or_else(|| {
                    properties.push((name, Vec::new()));

                    properties.len() - 1
                });
            let values = &mut properties[at].1;

            for member in members.iter().filter_map(|m| file.follow(m)) {
                let Some(name) = member.get(0).text().filter(|n| !n.is_empty()) else {
                    continue;
                };
                let value = match member.class.as_str() {
                    "IFCPROPERTYSINGLEVALUE" => scalar(member.get(2)),
                    "IFCQUANTITYLENGTH" | "IFCQUANTITYAREA" | "IFCQUANTITYVOLUME" | "IFCQUANTITYCOUNT"
                    | "IFCQUANTITYWEIGHT" | "IFCQUANTITYTIME" | "IFCQUANTITYNUMBER" => scalar(member.get(3)),
                    _ => None,
                };

                insert(values, name.to_owned(), value.unwrap_or(PropertyValue::Null));
            }
        }

        properties
    }

    /// What places the model: its unit, its first map conversion and its CRS's name, its first site's position, the
    /// first true north of its representation contexts
    fn placing(&self, unit: f64) -> Placing {
        let file = &self.file;
        let first = |class| file.ids(class).next().and_then(|id| file.entity(id));
        let conversion = first("IFCMAPCONVERSION");
        let projected_crs = conversion.as_ref().and_then(|c| file.follow(c.get(1)));
        let map_unit = projected_crs
            .as_ref()
            .and_then(|crs| file.follow(crs.get(6)))
            .and_then(|unit| self.metres_of(&unit));
        let map = conversion.as_ref().map(|c| {
            // Eastings, northings, height, x axis' abscissa and ordinate, scale
            let [e, n, h, ax, ay, scale] = [2, 3, 4, 5, 6, 7].map(|i| c.get(i).number());
            let [e, n, h] = [e, n, h].map(|length| length.unwrap_or(0.0));
            let metres = map_unit.unwrap_or_else(|| default_map_unit(unit, [e, n]));

            [
                e * metres,
                n * metres,
                h * metres,
                ax.unwrap_or(1.0),
                ay.unwrap_or(0.0),
                // Without one, a length of the project is the same length on the map
                scale.map_or(unit, |scale| scale * metres),
            ]
        });
        let crs = projected_crs.and_then(|crs| crs.get(0).text().map(str::to_owned));
        let site = first("IFCSITE").and_then(|site| {
            let [lat, lon] = [9, 10].map(|i| degrees(site.get(i)));

            Some([lon?, lat?, site.get(11).number().unwrap_or(0.0) * unit])
        });
        // The site's latitude and longitude are those of its placement's origin. Its placement is in the file's frame:
        // a project has none
        let site_origin = first("IFCSITE").and_then(|site| {
            let placement = file.follow(file.follow(site.get(5))?.get(1))?;
            let location = file.follow(placement.get(0))?;

            Some([0, 1, 2].map(|i| location.get(0).items().get(i).and_then(Value::number).unwrap_or(0.0) * unit))
        });
        let north = file
            .ids("IFCGEOMETRICREPRESENTATIONCONTEXT")
            .filter_map(|id| file.entity(id))
            .find_map(|context| file.follow(context.get(5)))
            .map(|direction| {
                let ratios: Vec<f64> = direction.get(0).items().iter().filter_map(Value::number).collect();

                [
                    ratios.first().copied().unwrap_or(0.0),
                    ratios.get(1).copied().unwrap_or(1.0),
                ]
            });

        Placing {
            shift: [0.0; 3],
            unit,
            map,
            crs,
            site,
            site_origin: site_origin.unwrap_or_default(),
            north,
        }
    }
}

/// Metres of the unit of a map conversion's `eastings` and `northings` whose CRS names none: the project's (IFC 4.3,
/// `IfcProjectedCRS.MapUnit`). isard departs from it for the files in millimetres or centimetres that give metres
/// without saying so: metres where that is a place on the Earth, whose way round is 4·10⁷ m
fn default_map_unit(project: f64, [eastings, northings]: [f64; 2]) -> f64 {
    let is_on_earth_in_metres = eastings.abs().max(northings.abs()) < 4e7;

    if project < 0.1 && is_on_earth_in_metres {
        1.0
    } else {
        project
    }
}

/// Metres per unit of an SI prefix (`MILLI`); 1 without
fn prefix(value: &Value) -> f64 {
    let Value::Enum(name) = value else {
        return 1.0;
    };

    match name.as_str() {
        "EXA" => 1e18,
        "PETA" => 1e15,
        "TERA" => 1e12,
        "GIGA" => 1e9,
        "MEGA" => 1e6,
        "KILO" => 1e3,
        "HECTO" => 100.0,
        "DECA" => 10.0,
        "DECI" => 0.1,
        "CENTI" => 0.01,
        "MILLI" => 0.001,
        "MICRO" => 1e-6,
        _ => 1.0,
    }
}

/// A value as a property's: a text, a number, a boolean, an enumeration's name; None for a reference, a list, nothing
fn scalar(value: &Value) -> Option<PropertyValue> {
    match value.inner() {
        Value::Text(text) | Value::Enum(text) => Some(PropertyValue::Text(text.clone())),
        Value::Number(number) => Some(PropertyValue::Number(*number)),
        Value::Bool(b) => Some(PropertyValue::Bool(*b)),
        _ => None,
    }
}

/// `value` under `name`, in place of the one already there
fn insert<T>(entries: &mut Vec<(String, T)>, name: String, value: T) {
    match entries.iter_mut().find(|(n, _)| *n == name) {
        Some(entry) => entry.1 = value,
        None => entries.push((name, value)),
    }
}

/// Degrees of an IFC compound plane angle: degrees, minutes, seconds, millionths of a second (all of one sign)
fn degrees(value: &Value) -> Option<f64> {
    let Value::List(parts) = value else {
        return None;
    };
    let part = |i: usize| parts.get(i).and_then(Value::number).unwrap_or(0.0);

    Some(part(0) + part(1) / 60.0 + part(2) / 3600.0 + part(3) / 3600e6)
}

/// Degrees clockwise from the north of the direction (x, y) in a plan whose y would be north
fn bearing(x: f64, y: f64) -> f64 {
    x.atan2(y).to_degrees()
}

/// Where a model's origin stands: by its map conversion when its CRS is known (the origin in the file's frame, before
/// web-ifc's shift, taken to the map's eastings and northings, then to longitude and latitude; its north turned by
/// the conversion's x axis and the grid's convergence there), else by its site's latitude and longitude turned by its
/// true north; None when the file says neither
#[must_use]
pub fn place(placing: &Placing) -> Option<Place> {
    // The origin in the file's frame (metres, z up): web-ifc's y-up shift undone
    let [sx, sy, sz] = placing.shift;
    let (x, y, z) = (-sx, sz, -sy);
    let projected = placing.map.zip(placing.crs.as_deref().and_then(Crs::from_name));

    if let Some(([e, n, h, ax, ay, scale], crs)) = projected {
        let length = ax.hypot(ay);
        let (a, b) = if length > 0.0 {
            (ax / length, ay / length)
        } else {
            (ax, ay)
        };
        // The conversion's scale takes the project's units to the map's; the geometry is in metres already
        let k = scale / placing.unit;
        let lon_lat = crs.inverse(DVec2::new(e + k * (a * x - b * y), n + k * (b * x + a * y)));

        return Some(Place {
            lon_lat,
            elevation: h + k * z,
            heading: bearing(-b, a) + crs.convergence(lon_lat.x, lon_lat.y).to_degrees(),
            by: PlacedBy::Map,
        });
    }

    let [lon, lat, elevation] = placing.site?;
    // The true north in the plan: the plan's y turned from it the other way
    let [nx, ny] = placing.north.unwrap_or([0.0, 1.0]);
    let heading = -bearing(nx, ny);
    let (sin, cos) = heading.to_radians().sin_cos();
    let [site_x, site_y, site_z] = placing.site_origin;
    let (x, y, z) = (x - site_x, y - site_y, z - site_z);
    // The origin's offset from the site's, in metres, the plan turned to the north
    let (east, north) = (x * cos + y * sin, -x * sin + y * cos);
    let metres_per_degree = Body::EARTH.metres_per_degree();

    Some(Place {
        lon_lat: DVec2::new(
            lon + east / (metres_per_degree * lat.to_radians().cos()),
            lat + north / metres_per_degree,
        ),
        elevation: elevation + z,
        heading,
        by: PlacedBy::Site,
    })
}

/// An element's triangles in one color, as web-ifc meshes them: in the model's frame (y up, its north toward +z),
/// metres
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// Its element's index in `Model::elements`
    pub feature: u32,
    /// RGBA from 0 to 1, as the file gives it and the screen shows it
    pub color: [f32; 4],
    /// x, y, z per vertex
    pub positions: Vec<f32>,
    /// Triangles, three indices of `positions`' vertices each
    pub indices: Vec<u32>,
}

/// Parts of one color put together: their positions one after the other, each vertex its element, their triangles
/// moved to their vertices
#[derive(Clone, Debug, PartialEq)]
pub struct ColorGroup {
    /// RGBA from 0 to 1, as the file gives it and the screen shows it
    pub color: [f32; 4],
    /// x, y, z per vertex
    pub positions: Vec<f32>,
    /// The element of each vertex
    pub features: Vec<f32>,
    /// Triangles
    pub indices: Vec<u32>,
}

/// Parts put together by color (to a thousandth), in the order each color first comes
#[must_use]
pub fn group_by_color<'a>(parts: impl IntoIterator<Item = &'a Part>) -> Vec<ColorGroup> {
    let mut groups: Vec<ColorGroup> = Vec::new();
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a color's channels, between 0 and 1, to a thousandth"
    )]
    let key = |color: [f32; 4]| color.map(|c| (c * 1000.0).round() as i32);

    for part in parts {
        let at = groups
            .iter()
            .position(|g| key(g.color) == key(part.color))
            .unwrap_or_else(|| {
                groups.push(ColorGroup {
                    color: part.color,
                    positions: Vec::new(),
                    features: Vec::new(),
                    indices: Vec::new(),
                });
                groups.len() - 1
            });
        let group = &mut groups[at];
        let first = u32::try_from(group.features.len()).unwrap_or(u32::MAX);
        #[expect(clippy::cast_precision_loss, reason = "an element's number, far under 2^24")]
        let feature = part.feature as f32;

        group.positions.extend(&part.positions);
        group
            .features
            .extend(std::iter::repeat_n(feature, part.positions.len() / 3));
        group.indices.extend(part.indices.iter().map(|i| i + first));
    }

    groups
}

/// A model's mesh of its elements' parts: a primitive per storey and color, the storeys in `model`'s order (a storey
/// shown or hidden is its primitives), its y-up turned to the map's z-up around `anchor` (in z-up metres of the
/// model), else around the center of its bounds; with each primitive's storey. A model meshed storey by storey gives
/// the next storeys the first one's anchor, so that their primitives go together
#[must_use]
pub fn mesh(parts: &[Part], model: &Model, anchor: Option<DVec3>) -> (Mesh, Vec<u32>) {
    let storey_of = |part: &Part| model.elements.get(part.feature as usize).map_or(0, |e| e.storey);
    let turn = gltf::y_up_to_z_up();
    let groups: Vec<(u32, ColorGroup)> = (0..u32::try_from(model.storeys.len().max(1)).unwrap_or(u32::MAX))
        .flat_map(|storey| {
            group_by_color(parts.iter().filter(|p| storey_of(p) == storey))
                .into_iter()
                .map(move |group| (storey, group))
        })
        .collect();
    let anchor = anchor.unwrap_or_else(|| {
        let corners: Vec<DVec3> = groups
            .iter()
            .flat_map(|(_, g)| g.positions.as_chunks::<3>().0.iter())
            .map(|&[x, y, z]| turn.transform_point3(DVec3::new(f64::from(x), f64::from(y), f64::from(z))))
            .collect();

        gltf::center(&corners).unwrap_or(DVec3::ZERO)
    });
    let to_anchor = DMat4::from_translation(-anchor) * turn;
    let storeys = groups.iter().map(|(storey, _)| *storey).collect();
    let primitives = groups
        .into_iter()
        .map(|(_, group)| {
            #[expect(
                clippy::cast_possible_truncation,
                reason = "metres around the model's center, in f32 as the GPU takes them"
            )]
            let positions = group
                .positions
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|&[x, y, z]| {
                    to_anchor
                        .transform_point3(DVec3::new(f64::from(x), f64::from(y), f64::from(z)))
                        .to_array()
                        .map(|v| v as f32)
                })
                .collect();

            Primitive {
                uvs: vec![0.0; group.features.len() * 2].into(),
                positions,
                indices: group.indices.into(),
                image: None,
                wrap: Default::default(),
                color: group.color,
                features: Some(Rc::from(group.features)),
                skin: None,
                morph: None,
            }
        })
        .collect();

    (
        Mesh {
            anchor,
            primitives,
            images: Vec::new(),
            points: Vec::new(),
            splats: Vec::new(),
            rig: None,
            listed_features: model.elements.len(),
        },
        storeys,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file of two storeys given in the wrong order, a wall in each, a slab outside any, in millimetres
    const FILE: &str = "ISO-10303-21;\nHEADER;FILE_SCHEMA(('IFC4'));ENDSEC;\nDATA;\n\
        #1=IFCPROJECT('p',$,'P',$,$,$,$,$,#2);\n#2=IFCUNITASSIGNMENT((#3));\n\
        #3=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);\n#4=IFCBUILDING('b',$,'B',$,$,$,$,$,$,$,$,$);\n\
        #5=IFCBUILDINGSTOREY('s1',$,'Upper',$,$,$,$,$,.ELEMENT.,3000.);\n\
        #6=IFCBUILDINGSTOREY('s0',$,'Ground',$,$,$,$,$,.ELEMENT.,0.);\n\
        #7=IFCWALL('w1',$,'Wall up',$,$,$,$,'t1',.SOLIDWALL.);\n#8=IFCWALL('w0',$,'Wall',$,$,$,$,$,$);\n\
        #9=IFCSLAB('sl',$,'Slab',$,$,$,$,$,$);\n\
        #10=IFCRELAGGREGATES('a',$,$,$,#1,(#4));\n#11=IFCRELAGGREGATES('a',$,$,$,#4,(#5,#6));\n\
        #12=IFCRELCONTAINEDINSPATIALSTRUCTURE('c',$,$,$,(#7),#5);\n\
        #13=IFCRELCONTAINEDINSPATIALSTRUCTURE('c',$,$,$,(#8),#6);\n#14=IFCRELAGGREGATES('a',$,$,$,#1,(#9));\n\
        #15=IFCPROPERTYSET('ps',$,'Pset_WallCommon',$,(#16,#17));\n\
        #16=IFCPROPERTYSINGLEVALUE('IsExternal',$,IFCBOOLEAN(.T.),$);\n\
        #17=IFCPROPERTYSINGLEVALUE('Reference',$,IFCIDENTIFIER('W-1'),$);\n\
        #18=IFCRELDEFINESBYPROPERTIES('r',$,$,$,(#7,#8),#15);\nENDSEC;\nEND-ISO-10303-21;\n";

    #[test]
    fn a_model_gives_its_storeys_from_the_lowest_up_its_elements_and_their_properties_when_asked() {
        let document = Document::read(FILE.as_bytes()).unwrap();
        let model = document.model().unwrap();
        let names = |m: &Model| m.storeys.iter().map(|s| s.name.clone()).collect::<Vec<_>>();

        assert_eq!(names(&model), ["Site", "Ground", "Upper"]);
        assert!(
            (model.storeys[2].elevation - 3.0).abs() < 1e-12,
            "millimetres to metres"
        );
        assert_eq!(
            model
                .elements
                .iter()
                .map(|e| (e.name.as_str(), e.storey))
                .collect::<Vec<_>>(),
            [("Wall up", 2), ("Wall", 1), ("Slab", 0)]
        );
        assert_eq!(model.elements[0].class, "IfcWall");
        assert_eq!(model.storeys[2].elements, [0]);
        assert_eq!(
            document.properties(model.elements[0].id),
            vec![
                (
                    "Attributes".to_owned(),
                    vec![
                        ("GlobalId".to_owned(), PropertyValue::Text("w1".to_owned())),
                        ("Name".to_owned(), PropertyValue::Text("Wall up".to_owned())),
                        ("Tag".to_owned(), PropertyValue::Text("t1".to_owned())),
                        ("PredefinedType".to_owned(), PropertyValue::Text("SOLIDWALL".to_owned())),
                    ]
                ),
                (
                    "Pset_WallCommon".to_owned(),
                    vec![
                        ("IsExternal".to_owned(), PropertyValue::Bool(true)),
                        ("Reference".to_owned(), PropertyValue::Text("W-1".to_owned())),
                    ]
                ),
            ]
        );
        assert!((model.placing.unit - 0.001).abs() < 1e-15);
        assert_eq!(model.placing.site, None);
    }

    #[test]
    fn a_site_s_position_is_that_of_its_placement() {
        let file = FILE.replace(
            "ENDSEC;\nEND-ISO",
            "#90=IFCCARTESIANPOINT((500000.,200000.,3000.));\n#91=IFCAXIS2PLACEMENT3D(#90,$,$);\n\
             #92=IFCLOCALPLACEMENT($,#91);\n\
             #93=IFCSITE('s',$,'Site',$,$,#92,$,$,.ELEMENT.,(45,0,0),(5,0,0),100000.,$,$);\nENDSEC;\nEND-ISO",
        );
        let placing = Document::read(file.as_bytes()).unwrap().model().unwrap().placing;
        let origin = place(&placing).unwrap();
        let metres = Body::EARTH.metres_per_degree();

        assert_eq!(placing.site_origin, [500.0, 200.0, 3.0]);
        assert!((origin.lon_lat.x - (5.0 - 500.0 / (metres * 45f64.to_radians().cos()))).abs() < 1e-9);
        assert!((origin.lon_lat.y - (45.0 - 200.0 / metres)).abs() < 1e-9);
        assert_eq!(origin.elevation, 97.0);
    }

    #[test]
    fn an_element_has_its_type_s_properties_but_for_those_it_says_otherwise() {
        let file = FILE.replace(
            "ENDSEC;\nEND-ISO",
            "#40=IFCWALLTYPE('t',$,'Thick',$,$,(#41,#42),$,$,$,.SOLIDWALL.);\n#43=IFCRELDEFINESBYTYPE('rt',$,$,$,(#7),#40);\n\
             #41=IFCPROPERTYSET('p1',$,'Pset_WallCommon',$,(#44,#45));\n#42=IFCELEMENTQUANTITY('q',$,'Times',$,$,(#46));\n\
             #44=IFCPROPERTYSINGLEVALUE('IsExternal',$,IFCBOOLEAN(.F.),$);\n\
             #45=IFCPROPERTYSINGLEVALUE('FireRating',$,IFCLABEL('REI 90'),$);\n\
             #46=IFCQUANTITYTIME('Setting',$,$,3600.);\nENDSEC;\nEND-ISO",
        );
        let properties = Document::read(file.as_bytes()).unwrap().properties(7);
        let of = |set: &str, name: &str| {
            let (_, values) = properties.iter().find(|(n, _)| n == set)?;

            values.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone())
        };

        assert_eq!(
            of("Pset_WallCommon", "FireRating"),
            Some(PropertyValue::Text("REI 90".into()))
        );
        assert_eq!(
            of("Pset_WallCommon", "IsExternal"),
            Some(PropertyValue::Bool(true)),
            "its own"
        );
        assert_eq!(of("Times", "Setting"), Some(PropertyValue::Number(3600.0)));
    }

    #[test]
    fn a_map_conversion_without_a_scale_keeps_metres() {
        // In millimetres, along the map's axes; the geometry brought 100 m west
        let file = FILE.replace(
            "ENDSEC;\nEND-ISO",
            "#30=IFCMAPCONVERSION(#31,#32,650000.,6860000.,35.,1.,0.,$);\n#32=IFCPROJECTEDCRS('EPSG:2154',$,$,$,$,$,$);\n\
             ENDSEC;\nEND-ISO",
        );
        let mut placing = Document::read(file.as_bytes()).unwrap().model().unwrap().placing;

        placing.shift = [-100.0, 0.0, 0.0];

        let placed = place(&placing).unwrap();
        let there = Crs::from_epsg(2154)
            .unwrap()
            .forward(placed.lon_lat.x, placed.lon_lat.y);

        assert!((there - DVec2::new(650_100.0, 6_860_000.0)).length() < 1e-3, "{there}");
    }

    #[test]
    fn a_map_conversion_is_in_its_crs_s_unit_or_the_project_s() {
        let placed_at = |conversion: &str, map_unit: &str| {
            let file = FILE.replace(
                "ENDSEC;\nEND-ISO",
                &format!(
                    "#30=IFCMAPCONVERSION(#31,#32,{conversion});\n\
                     #32=IFCPROJECTEDCRS('EPSG:2154',$,$,$,$,$,{map_unit});\n#33=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);\n\
                     ENDSEC;\nEND-ISO"
                ),
            );
            let placed = place(&Document::read(file.as_bytes()).unwrap().model().unwrap().placing).unwrap();

            (placed.lon_lat, placed.elevation)
        };
        let expected = placed_at("650000.,6860000.,35.,1.,0.,0.001", "#33");
        // A project in millimetres whose CRS names no unit
        let in_millimetres = placed_at("650000000.,6860000000.,35000.,1.,0.,1.", "$");

        assert!(
            (in_millimetres.0 - expected.0).length() < 1e-9,
            "{in_millimetres:?} {expected:?}"
        );
        assert!((in_millimetres.1 - expected.1).abs() < 1e-9);
    }

    #[test]
    fn a_mesh_has_a_primitive_per_storey_and_color_turned_to_z_up() {
        let model = Document::read(FILE.as_bytes()).unwrap().model().unwrap();
        let triangle = |feature, color, y| Part {
            feature,
            color,
            positions: vec![0.0, y, 0.0, 1.0, y, 0.0, 0.0, y, 1.0],
            indices: vec![0, 1, 2],
        };
        let grey = [0.5, 0.5, 0.5, 1.0];
        let (mesh, storeys) = mesh(
            &[
                triangle(0, grey, 3.0),
                triangle(1, grey, 0.0),
                triangle(2, [1.0, 0.0, 0.0, 1.0], 0.0),
            ],
            &model,
            None,
        );

        assert_eq!(
            storeys,
            [0, 1, 2],
            "the site's slab, the ground's wall, the upper one's"
        );
        assert_eq!(mesh.primitives[2].features.as_deref(), Some(&[0.0_f32; 3][..]));
        // y up to z up: the upper wall at 3 m above the lowest point, 1.5 m above the center
        assert!((mesh.primitives[2].positions[2] - 1.5).abs() < 1e-6);
        assert_eq!(mesh.listed_features, 3);
    }
}
