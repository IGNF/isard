// What the viewshed's filters over the frame read (`tint.wgsl`, `volume.wgsl`): the result's colors and the observers'
// accumulation (`compare.wgsl`: red seen by some observer, green within the reach of one; blue and alpha the same for
// the space the camera's ray crosses, the coverage volume)

struct Tint {
  visible: vec4<f32>,
  // w: the opacity
  hidden: vec4<f32>,
}

@group(0) @binding(0) var<uniform> tint: Tint;
@group(0) @binding(1) var accumulation: texture_2d<f32>;
