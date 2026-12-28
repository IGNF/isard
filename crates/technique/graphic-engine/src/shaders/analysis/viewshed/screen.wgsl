// A triangle over the screen (the passes of the viewsheds and the projectors over the frame)

struct Screen {
  @builtin(position) position: vec4<f32>,
}

@vertex
fn vertex_screen(@builtin(vertex_index) i: u32) -> Screen {
  let p = fullscreen(i);
  var out: Screen;

  out.position = vec4<f32>(p, 0.0, 1.0);

  return out;
}
