//! What an application gives its own WGSL (the ground layers, the shader layers, a custom material's): its uniforms,
//! declared with their types when the layer is made and read as `u.<name>`, laid out as WGSL lays a uniform struct
//! out (std140's rules: a vec3 aligned as a vec4, a matrix's columns so), written by name. One layout for every
//! backend, so that the page's numbers land where the WGSL reads them whatever draws it.
//!
//! Their declarations, two layouts of the layer's group, the uniforms at binding 1 in both:
//! - `declarations`, the ground layers' (`isard-bindings-engine`'s `render::shared::inputs`): the samplers at 2 and 3, the
//!   textures from 4;
//! - a custom material's (the shader layers, native or the page's: `crates/technique/graphic-engine/src/renderer/custom.rs`): the
//!   textures from 2, the samplers past them, so that a group's objects are the uniforms then the textures, the object
//!   of binding `i + 1` at `i` as every group binds them (the samplers are the backend's, not objects).
//!
//! Technique level: the WGSL of what an application declares, without knowing the application nor the backend.

use std::collections::BTreeMap;
use std::fmt::Write as _;

/// The scalar a uniform's numbers are written as
#[derive(Clone, Copy, Debug, PartialEq)]
enum Scalar {
    F32,
    I32,
    U32,
}

/// A uniform's type: its scalar, its columns and rows (1 for a scalar or a vector's columns), as WGSL lays it out
#[derive(Clone, Copy, Debug, PartialEq)]
struct UniformType {
    scalar: Scalar,
    columns: usize,
    rows: usize,
}

impl UniformType {
    /// A type by its WGSL name (`f32`, `vec3f`, `vec2<u32>`, `mat4x4f`…); None for another
    fn parse(name: &str) -> Option<Self> {
        let name: String = name.chars().filter(|c| !c.is_whitespace()).collect();
        let scalar_of = |s: &str| match s {
            "f" | "f32" => Some(Scalar::F32),
            "i" | "i32" => Some(Scalar::I32),
            "u" | "u32" => Some(Scalar::U32),
            _ => None,
        };
        let dims = |s: &str| s.parse::<usize>().ok().filter(|n| (2..=4).contains(n));

        if let Some(scalar) = scalar_of(&name).filter(|_| name.len() == 3) {
            return Some(Self {
                scalar,
                columns: 1,
                rows: 1,
            });
        }
        if let Some(rest) = name.strip_prefix("vec") {
            let rows = dims(&rest[..1])?;
            let scalar = scalar_of(rest[1..].trim_start_matches('<').trim_end_matches('>'))?;

            return Some(Self {
                scalar,
                columns: 1,
                rows,
            });
        }

        let rest = name.strip_prefix("mat")?;
        let (columns, rows) = (dims(rest.get(..1)?)?, dims(rest.get(2..3)?)?);

        (rest.get(1..2)? == "x"
            && scalar_of(rest[3..].trim_start_matches('<').trim_end_matches('>')) == Some(Scalar::F32))
        .then_some(Self {
            scalar: Scalar::F32,
            columns,
            rows,
        })
    }

    /// Its WGSL name
    fn wgsl(self) -> String {
        let scalar = match self.scalar {
            Scalar::F32 => "f32",
            Scalar::I32 => "i32",
            Scalar::U32 => "u32",
        };

        match (self.columns, self.rows) {
            (1, 1) => scalar.to_owned(),
            (1, n) => format!("vec{n}<{scalar}>"),
            (c, r) => format!("mat{c}x{r}<{scalar}>"),
        }
    }

    /// Bytes between its columns (a vec3's column takes a vec4's), and its alignment
    fn column_stride(self) -> usize {
        if self.rows == 3 { 16 } else { self.rows * 4 }
    }

    fn align(self) -> usize {
        self.column_stride().max(4)
    }

    /// Its size in a uniform buffer
    fn size(self) -> usize {
        if self.columns == 1 {
            self.rows * 4
        } else {
            self.columns * self.column_stride()
        }
    }
}

/// The uniforms of the application's code: each by name, its type and offset, laid out as WGSL does
pub struct UniformLayout {
    fields: BTreeMap<String, (UniformType, usize)>,
    /// In declaration order
    order: Vec<String>,
    /// Its buffer's size (bytes): a multiple of 16, as WebGL2 binds it
    pub size: usize,
}

/// The declarations of a layer's inputs in its shader, in `group`: the uniforms of `layout` (`u`), the samplers, then
/// the textures' (`textures`)
#[must_use]
pub fn declarations(layout: &UniformLayout, textures: &str, group: u32) -> String {
    format!(
        "{}@group({group}) @binding(2) var isard_linear: sampler;\n@group({group}) @binding(3) var isard_nearest: sampler;\n{textures}",
        layout.wgsl(group)
    )
}

impl UniformLayout {
    /// The layout of `declarations` (each a name and its WGSL type, in order), laid out as WGSL does
    ///
    /// # Errors
    ///
    /// A name not WGSL's, or a type it does not take
    pub fn new(declarations: &[(String, String)]) -> Result<Self, String> {
        let mut fields = BTreeMap::new();
        let mut order = Vec::new();
        let mut size = 0usize;

        for (name, kind) in declarations {
            if !is_wgsl_name(name) {
                return Err(format!("uniform {name:?}: not a WGSL name"));
            }

            let uniform_type =
                UniformType::parse(kind).ok_or_else(|| format!("uniform {name}: unknown type {kind}"))?;
            let offset = size.next_multiple_of(uniform_type.align());

            size = offset + uniform_type.size();
            fields.insert(name.clone(), (uniform_type, offset));
            order.push(name.clone());
        }

        Ok(Self {
            fields,
            order,
            size: size.max(4).next_multiple_of(16),
        })
    }

    /// The WGSL of the struct (`u` in the shader, binding 1 of `group`), padded to its buffer's size (a multiple of
    /// 16 bytes, as WebGL2 binds it); a placeholder member when there is none
    #[must_use]
    pub fn wgsl(&self, group: u32) -> String {
        let end = self
            .fields
            .values()
            .map(|(uniform_type, offset)| offset + uniform_type.size())
            .max()
            .unwrap_or(0);
        let declared = self.order.iter().fold(String::new(), |mut out, name| {
            let _ = writeln!(out, "  {name}: {},", self.fields[name].0.wgsl());

            out
        });
        let members = (0..(self.size - end) / 4).fold(declared, |mut out, pad| {
            let _ = writeln!(out, "  isard_pad{pad}: f32,");

            out
        });

        format!("struct Uniforms {{\n{members}}}\n@group({group}) @binding(1) var<uniform> u: Uniforms;\n")
    }

    /// Writes `values` (column major for matrices, the vec3 columns padded) as uniform `name` into `bytes`
    ///
    /// # Errors
    ///
    /// No uniform of that name, or values not of its type
    pub fn write(&self, bytes: &mut [u8], name: &str, values: &[f64]) -> Result<(), String> {
        let &(uniform_type, offset) = self
            .fields
            .get(name)
            .ok_or_else(|| format!("no uniform {name} declared"))?;
        let (columns, rows) = (uniform_type.columns, uniform_type.rows);

        if values.len() != columns * rows {
            return Err(format!(
                "uniform {name}: {} numbers, {} expected",
                values.len(),
                columns * rows
            ));
        }
        for (index, &value) in values.iter().enumerate() {
            let at = offset + (index / rows) * uniform_type.column_stride() + (index % rows) * 4;
            let word = match uniform_type.scalar {
                Scalar::F32 => (value as f32).to_le_bytes(),
                Scalar::I32 => (value as i32).to_le_bytes(),
                Scalar::U32 => (value as u32).to_le_bytes(),
            };

            bytes[at..at + 4].copy_from_slice(&word);
        }

        Ok(())
    }
}

/// Whether the application's name of a uniform or a texture can be a WGSL identifier
#[must_use]
pub fn is_wgsl_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::UniformLayout;

    fn layout(declared: &[(&str, &str)]) -> UniformLayout {
        let declared: Vec<(String, String)> = declared
            .iter()
            .map(|(n, t)| ((*n).to_owned(), (*t).to_owned()))
            .collect();

        UniformLayout::new(&declared).expect("uniforms WGSL takes")
    }

    fn word(bytes: &[u8], at: usize) -> [u8; 4] {
        bytes[at..at + 4].try_into().expect("four bytes")
    }

    #[test]
    fn a_vec3_is_aligned_as_a_vec4_and_the_buffer_padded_to_16() {
        let uniforms = layout(&[("radius", "f32"), ("tint", "vec3f"), ("hovered", "i32")]);
        let mut bytes = vec![0; uniforms.size];

        // radius at 0, tint at 16 (a vec3's alignment), hovered right after it at 28; 32 bytes in all
        assert_eq!(uniforms.size, 32);
        uniforms
            .write(&mut bytes, "tint", &[1.0, 2.0, 3.0])
            .expect("tint declared");
        uniforms
            .write(&mut bytes, "hovered", &[-1.0])
            .expect("hovered declared");
        assert_eq!(word(&bytes, 16), 1.0f32.to_le_bytes());
        assert_eq!(word(&bytes, 24), 3.0f32.to_le_bytes());
        assert_eq!(word(&bytes, 28), (-1i32).to_le_bytes());
        assert!(uniforms.wgsl(1).contains("  tint: vec3<f32>,\n  hovered: i32,\n"));
    }

    #[test]
    fn a_mat3_s_columns_take_a_vec4_each() {
        let uniforms = layout(&[("turn", "mat3x3f")]);
        let mut bytes = vec![0; uniforms.size];

        uniforms
            .write(&mut bytes, "turn", &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0])
            .expect("turn declared");
        assert_eq!(uniforms.size, 48);
        assert_eq!(word(&bytes, 16), 4.0f32.to_le_bytes());
        assert_eq!(word(&bytes, 40), 9.0f32.to_le_bytes());
    }

    #[test]
    fn a_wrong_name_count_or_type_is_refused() {
        let uniforms = layout(&[("radius", "f32")]);
        let mut bytes = vec![0; uniforms.size];

        assert!(uniforms.write(&mut bytes, "height", &[1.0]).is_err());
        assert!(uniforms.write(&mut bytes, "radius", &[1.0, 2.0]).is_err());
        assert!(UniformLayout::new(&[("r".to_owned(), "vec5f".to_owned())]).is_err());
        assert!(UniformLayout::new(&[("a b".to_owned(), "f32".to_owned())]).is_err());
    }
}
