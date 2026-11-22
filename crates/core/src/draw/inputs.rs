//! What an application gives its own WGSL (the ground layers, the shader layers, a custom material's): its uniforms,
//! declared with their types when the layer is made and read as `u.<name>`, laid out as WGSL lays a uniform struct
//! out (std140's rules: a vec3 aligned as a vec4, a matrix's columns so), written by name; and their declarations,
//! binding 1 of the layer's group, the samplers at 2 and 3, the textures after. Any backend's: wgpu's page layers
//! read them, the custom materials too.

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
