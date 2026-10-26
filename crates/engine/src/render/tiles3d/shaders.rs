//! The shaders of a 3D Tiles layer (over `gl::vertex_shader` and `gl::fragment_shader`) and their uniforms

use crate::render::gl;

/// The meshes: positions around the tile's anchor, in f32, the matrix worked out in f64
pub(super) const VERTEX: &str = r"uniform mat4 u_matrix;
layout(location = 0) in vec3 a_position;
layout(location = 1) in vec2 a_uv;
out vec2 v_uv;
out vec3 v_position;
void main() {
  v_uv = a_uv;
  v_position = a_position;
  gl_Position = u_matrix * vec4(a_position, 1.0);
}";

/// The picking pass: each feature of a tile its handle, the tile's first one (`u_base`) plus the feature
pub(super) const PICK_VERTEX: &str = r"uniform mat4 u_matrix;
layout(location = 0) in vec3 a_position;
layout(location = 7) in float a_feature;
flat out float v_feature;
void main() {
  v_feature = a_feature;
  gl_Position = u_matrix * vec4(a_position, 1.0);
}";

/// The handle + 1 in RGB (24 bits, little end in red: `pick_color`) and the layer in alpha, as the other picking passes
pub(super) const PICK_FRAGMENT: &str = r"
uniform float u_base;
uniform float u_count;
uniform float u_layer;
flat in float v_feature;
out vec4 color;
void main() {
  highp uint id = uint(u_base + clamp(floor(v_feature + 0.5), 0.0, u_count - 1.0)) + 1u;
  color = pick_color(id, u_layer);
}";

/// Textured or tinted, the untextured faces shaded by their slope to the light
pub(super) const FRAGMENT: &str = r"uniform sampler2D u_texture;
uniform float u_textured;
uniform float u_opacity;
// The layer's color (alpha 1 when it has one): it tints the textures and is the color of the untextured meshes
uniform vec4 u_color;
// Toward the light, ECEF axes (from the north-west and above, at the tile)
uniform vec3 u_light;
in vec2 v_uv;
in vec3 v_position;
out vec4 color;
void main() {
  vec4 plain = u_color.a > 0.5 ? vec4(u_color.rgb, 1.0) : vec4(0.8, 0.8, 0.8, 1.0);
  vec4 c = u_textured > 0.5 ? texture(u_texture, v_uv) * vec4(u_color.a > 0.5 ? u_color.rgb : vec3(1.0), 1.0) : plain;
  if (u_textured < 0.5) {
    // Untextured (buildings without their photos): each face shaded by its slope to the light, from the screen
    // derivatives of the position; a textured mesh has its light in its photos
    vec3 n = normalize(cross(dFdx(v_position), dFdy(v_position)));
    c.rgb *= 0.55 + 0.45 * abs(dot(n, u_light));
  }
  color = vec4(c.rgb, c.a * u_opacity);
}";

gl::uniform_struct! {
    /// Uniforms of the meshes' program
    pub(super) struct MeshUniforms {
        matrix: "u_matrix",
        texture: "u_texture",
        textured: "u_textured",
        opacity: "u_opacity",
        color: "u_color",
        light: "u_light",
    }
}

gl::uniform_struct! {
    /// Uniforms of the picking program: the matrix, the tile's first handle and its count, the layer
    pub(super) struct PickUniforms {
        matrix: "u_matrix",
        base: "u_base",
        count: "u_count",
        layer: "u_layer",
    }
}
