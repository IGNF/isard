//! What an application gives its own WGSL (the ground layers, the shader layers, a custom material's): its uniforms,
//! declared with their types when the layer is made and read as `u.<name>`, laid out as WGSL lays a uniform struct
//! out (WGSL's rules for a uniform buffer: a vec3 aligned as a vec4, a matrix's columns so), written by name. One
//! layout for every backend, so that the page's numbers land where the WGSL reads them whatever draws it.
//!
//! They are declared in the layer's group by its material (`crate::renderer::custom`), the same for both kinds of
//! layers: the uniforms at binding 1, the textures from 2, the samplers past them. A group's objects are then the
//! uniforms and the textures, the object of binding `i + 1` at `i` as every group binds them (the samplers are the
//! backend's, not objects).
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
            let rows = dims(rest.get(..1)?)?;
            let scalar = scalar_of(rest.get(1..)?.trim_start_matches('<').trim_end_matches('>'))?;

            return Some(Self {
                scalar,
                columns: 1,
                rows,
            });
        }

        let rest = name.strip_prefix("mat")?;
        let (columns, rows) = (dims(rest.get(..1)?)?, dims(rest.get(2..3)?)?);

        (rest.get(1..2)? == "x"
            && scalar_of(rest.get(3..)?.trim_start_matches('<').trim_end_matches('>')) == Some(Scalar::F32))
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
    /// Its buffer's size (bytes): a multiple of 16
    pub size: usize,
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
    /// 16 bytes); a placeholder member when there is none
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
    /// WGSL's keywords (its specification, § Keyword Summary)
    const KEYWORDS: [&str; 27] = [
        "alias",
        "break",
        "case",
        "const",
        "const_assert",
        "continue",
        "continuing",
        "default",
        "diagnostic",
        "discard",
        "else",
        "enable",
        "false",
        "fn",
        "for",
        "if",
        "let",
        "loop",
        "override",
        "requires",
        "return",
        "struct",
        "switch",
        "true",
        "var",
        "while",
        "_",
    ];
    /// The names WGSL keeps for later (its specification, § Reserved Words)
    const RESERVED: &str = "NULL Self abstract active alignas alignof as asm asm_fragment async attribute auto await become cast \
         catch class co_await co_return co_yield coherent column_major common compile compile_fragment \
         concept const_cast consteval constexpr constinit crate debugger decltype delete demote \
         demote_to_helper do dynamic_cast enum explicit export extends extern external fallthrough filter \
         final finally friend from fxgroup get goto groupshared highp impl implements import inline \
         instanceof interface layout lowp macro macro_rules match mediump meta mod module move mut mutable \
         namespace new nil noexcept noinline nointerpolation non_coherent noncoherent noperspective null \
         nullptr of operator package packoffset partition pass patch pixelfragment precise precision premerge \
         priv protected pub public readonly ref regardless register reinterpret_cast require resource \
         restrict self set shared sizeof smooth snorm static static_assert static_cast std subroutine super \
         target template this thread_local throw trait try type typedef typeid typename typeof union unless \
         unorm unsafe unsized use using varying virtual volatile wgsl where with writeonly yield";

    name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && !name.starts_with("__")
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !KEYWORDS.contains(&name)
        && RESERVED.split(' ').all(|word| word != name)
}

/// The names `wgsl` declares outside its functions (functions, structs, constants, variables, aliases), in its order.
/// Read word by word: the engine on the web carries no WGSL parser
pub fn declared_names(wgsl: &str) -> impl Iterator<Item = &str> {
    let mut words = words(wgsl);
    let mut depth = 0usize;

    std::iter::from_fn(move || {
        while let Some(word) = words.next() {
            match word {
                "{" => depth += 1,
                "}" => depth = depth.saturating_sub(1),
                "fn" | "struct" | "alias" | "const" | "override" if depth == 0 => return words.next(),
                "var" if depth == 0 => {
                    let name = words.next()?;

                    if name != "<" {
                        return Some(name);
                    }

                    // Its address space and access first
                    words.find(|word| *word == ">")?;

                    return words.next();
                }
                _ => {}
            }
        }

        None
    })
}

/// The words of `wgsl` in turn, its names whole and its signs one by one, its spaces and comments left out
fn words(wgsl: &str) -> impl Iterator<Item = &str> {
    let mut rest = wgsl;

    std::iter::from_fn(move || {
        loop {
            rest = rest.trim_start();
            if rest.starts_with("//") {
                rest = rest.split_once('\n').map_or("", |(_, after)| after);
            } else if rest.starts_with("/*") {
                rest = after_comment(rest);
            } else {
                break;
            }
        }

        let first = rest.chars().next()?;
        let part = |c: char| c.is_alphanumeric() || c == '_';
        let end = if part(first) {
            rest.find(|c| !part(c)).unwrap_or(rest.len())
        } else {
            first.len_utf8()
        };
        let (word, after) = rest.split_at(end);

        rest = after;

        Some(word)
    })
}

/// What follows the block comment `wgsl` starts with, those nested in it left out too; nothing when it does not end
fn after_comment(wgsl: &str) -> &str {
    let mut depth = 0usize;
    let mut rest = wgsl;

    while let Some(at) = rest.find("/*").into_iter().chain(rest.find("*/")).min() {
        depth = if rest[at..].starts_with("/*") {
            depth + 1
        } else {
            depth - 1
        };
        rest = &rest[at + 2..];
        if depth == 0 {
            return rest;
        }
    }

    ""
}

#[cfg(test)]
mod tests {
    use super::UniformLayout;

    #[test]
    fn the_names_a_module_declares_are_found_without_its_locals_nor_its_comments() {
        let wgsl = "// fn commented() {}\n/* struct Out {} /* nested */ const NO: f32 = 1.0; */
            struct Own { @location(0) at: vec2f, }
            alias Pair = vec2<f32>;
            const HALF: f32 = 0.5; override CUT: bool = false;
            @group(0) @binding(0) var<uniform> u: Own;
            @group(0) @binding(1) var<storage, read_write> written: array<f32>;
            @group(0) @binding(2) var image: texture_2d<f32>;
            var<private> seed: u32;
            @fragment fn shade(in: Own) -> @location(0) vec4f { const inner = 1; var local = 2.0; { let fn_like = 3; } return vec4f(local); }";

        assert_eq!(
            super::declared_names(wgsl).collect::<Vec<_>>(),
            ["Own", "Pair", "HALF", "CUT", "u", "written", "image", "seed", "shade"]
        );
        // Cut short: no name, no end without end
        assert_eq!(super::declared_names("fn").count(), 0);
        assert_eq!(super::declared_names("var<").count(), 0);
        assert_eq!(super::declared_names("/* /* */ fn a() {}").count(), 0);
    }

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
    fn a_name_wgsl_does_not_take_is_refused() {
        for name in [
            "", "_", "__own", "2d", "é", "a-b", "fn", "let", "true", "from", "target",
        ] {
            assert!(!super::is_wgsl_name(name), "{name:?}");
        }
        for name in ["_a", "tint", "level2", "Fn"] {
            assert!(super::is_wgsl_name(name), "{name:?}");
        }
    }

    #[test]
    fn a_type_cut_short_or_not_wgsl_is_refused() {
        for kind in [
            "vec", "vecé", "vec3", "mat", "mat4", "mat4x", "mat4x4", "mat2é2f", "", "é",
        ] {
            let fields = [("tint".to_owned(), kind.to_owned())];

            assert!(super::UniformLayout::new(&fields).is_err(), "{kind:?}");
        }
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
