// The scene's surface on a pixel, from the camera's packed depth: read the same way by the shadows, the viewsheds and the
// projectors; after `COMMON` and `DEPTH`

struct Surface {
  // The surface's point (local frame): at the camera's depth, else on the plane z = 0 (`on_plane`)
  p: vec3<f32>,
  // The ends of the pixel's ray, on the near and far planes
  near: vec3<f32>,
  far: vec3<f32>,
  // The camera's depth there, 1 where nothing was drawn
  depth: f32,
  // The pixel's ray meets the plane z = 0, which is the ground (`flat_ground`: no relief)
  on_plane: bool,
}

// The surface at the pixel `position` of a target of `size`, whose depth is `packed`, the view's clip space taken back by
// `inverse`
fn surface_at(inverse: mat4x4<f32>, position: vec2<f32>, size: vec2<f32>, packed: vec4<f32>, flat_ground: bool) -> Surface {
  let uv = position / size;
  let ndc = vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
  let depth = unpack_depth(packed);
  let a = unprojected(inverse, ndc, -1.0);
  let b = unprojected(inverse, ndc, 1.0);
  let on_plane = flat_ground && a.z > b.z && a.z * b.z <= 0.0;
  let p = select(mix(a, b, a.z / (a.z - b.z)), unprojected(inverse, ndc, depth * 2.0 - 1.0), depth < 1.0);

  return Surface(p, a, b, depth, on_plane);
}
