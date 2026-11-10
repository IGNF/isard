// A triangle over the screen (`engine::viewshed`'s passes over the frame)

struct Screen {
  @builtin(position) position: vec4<f32>,
}

@vertex
fn vertex_screen(@builtin(vertex_index) i: u32) -> Screen {
  let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
  var out: Screen;

  out.position = vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);

  return out;
}
