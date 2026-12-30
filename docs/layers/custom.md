# Custom layers

Your own drawing in the map's frame, at its place among the layers: raw WebGPU or any library that can draw with an
existing `GPUDevice` (`render`), or your own WebGL in a canvas of yours (`renderCanvas`). As
MapLibre's custom layers, with the matrices to put it exactly on the map. For a three.js scene, [`isard/three`](#three-js)
does it all. In Python, this needs page-side code: see `js()` in [The whole API](../python/api).

```ts
const layer = map.addCustomLayer({
  renderingMode: '3d',
  onAdd(device, map) {
    // create pipelines, buffers, textures on the map's device (again on a new device after the GPU was lost)
  },
  render(device, frame) {
    const matrix = frame.matrixAt([2.4225, 48.8452], 0); // metres around that point: x east, y north, z up
    // encode and submit passes into frame.color (and frame.depth in '3d')
  },
  onRemove(device, map) {
    // destroy what onAdd created
  },
});
layer.moveBefore(labels);
layer.remove();
```

The map's render pass cannot be lent to the page: `render` draws into the layer's own targets, with the map's
`GPUDevice`, before the map draws its frame, and what it drew is laid over the frame at the layer's place: what is
under it is drawn first, what is above it after. The map draws frames on demand: for an animation, ask for one every
frame (`map.requestRender()` from `requestAnimationFrame`, or from `render` itself).

A [shader layer](./shader) instead hands the map your geometry and WGSL: drawn in a page and natively alike.
Without a browser (the native application) there is no page's `GPUDevice` nor canvas: `render` and `renderCanvas` have
no native counterpart yet, a layer of your own is a shader layer there.

## The targets

- `frame.color`: a `GPUTexture` at the canvas's size (`frame.width` × `frame.height` device pixels, format
  `frame.format`, `'rgba8unorm'`), cleared to transparent before each `render`. Its alpha is premultiplied: it is laid
  over the frame with `one`, `one-minus-src-alpha`. Store sRGB-encoded colors, as the canvas holds them.
- `frame.depth`, in the `'3d'` mode: a `GPUTexture` (`frame.depthFormat`, `'depth32float'`) holding the depth of the
  solid scene, the relief, the buildings, the 3D Tiles and the models: load it (`depthLoadOp: 'load'`) and test against
  it (`less-equal`), and what they hide of your drawing is hidden. It can be copied into a library's own depth target
  (`copyTextureToTexture`). Your drawing does not write into the frame's depth: the layers above it are not hidden by
  it.

In `'2d'` (the default) there is no depth: what you draw lies over what is under it.

## The matrices

`frame.matrixAt(lonLat, altitude)` is the model-view-projection matrix (16 numbers, column-major) of a local frame at
that position, in metres: x east, y north, z up, its origin at `altitude` metres above the ellipsoid (the relief is
drawn at its altitude times its exaggeration), with WebGPU's clip depth (0 to 1). It is made in double precision
relative to the camera, then handed over in single precision: what you draw stays exact to the millimetre at any zoom,
without the jitter of large coordinates in a `float`. The frame is flat (tangent to the globe there): draw within a
few kilometres of the position, and take one matrix per object for objects far apart. On the globe its axes follow the
sphere; past the horizon, hide what lies behind the globe yourself.

`frame.camera` is the camera of the frame (`center`, `zoom`, `pitch`, `bearing`).

The map is busy drawing while `render` runs: read the frame, not the map (`map.getCamera()` does not work then, the
engine being borrowed: read `frame.camera`); change layers or the camera in a `render` event listener or later. An error thrown by
`render` is reported in the console and the frame goes on.

## Lifecycle

`onAdd(device, map)` runs when the layer is added, and again on the device of a new engine when the GPU was lost and
given back (its objects were lost with the old one: create them again). `onRemove(device, map)` runs when the layer is
removed or the map destroyed. Drawn through `renderCanvas`, both get `undefined` for the device.

## Picking

A layer with a `pick(point)` is picked by `map.pick` and `map.pickFeature` where what it drew shows: in the `'3d'` mode
at the depth it drew at, before what stands behind it and hidden by what stands before it; in the `'2d'` mode over
everything. The hit's `object` is what `pick` answers at that point (the layer finds its own object there: a ray of its
own, a lookup in what it drew).

```ts
map.addCustomLayer({
  renderingMode: '3d',
  render(device, frame) { /* … */ },
  pick: (point) => myObjectAt(point),
});
```

## Raw WebGPU

A triangle 200 metres wide standing on the ground:

```ts
const at: [number, number] = [2.4225, 48.8452];
let pipeline: GPURenderPipeline;
let vertices: GPUBuffer;
let uniforms: GPUBuffer;
let group: GPUBindGroup;

map.addCustomLayer({
  renderingMode: '3d',
  onAdd(device) {
    const module = device.createShaderModule({
      code: `
        @group(0) @binding(0) var<uniform> matrix: mat4x4<f32>;
        @vertex fn vertex(@location(0) p: vec3<f32>) -> @builtin(position) vec4<f32> {
          return matrix * vec4<f32>(p, 1.0);
        }
        @fragment fn fragment() -> @location(0) vec4<f32> {
          return vec4<f32>(0.81, 0.27, 0.18, 0.9); // premultiplied
        }`,
    });
    pipeline = device.createRenderPipeline({
      layout: 'auto',
      vertex: { module, buffers: [{ arrayStride: 12, attributes: [{ shaderLocation: 0, offset: 0, format: 'float32x3' }] }] },
      fragment: { module, targets: [{ format: 'rgba8unorm' }] },
      depthStencil: { format: 'depth32float', depthWriteEnabled: true, depthCompare: 'less-equal' },
    });
    // Metres around `at`: x east, y north, z up
    vertices = device.createBuffer({ size: 36, usage: GPUBufferUsage.VERTEX, mappedAtCreation: true });
    new Float32Array(vertices.getMappedRange()).set([-100, 0, 0, 100, 0, 0, 0, 0, 150]);
    vertices.unmap();
    uniforms = device.createBuffer({ size: 64, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST });
    group = device.createBindGroup({ layout: pipeline.getBindGroupLayout(0), entries: [{ binding: 0, resource: { buffer: uniforms } }] });
  },
  render(device, frame) {
    device.queue.writeBuffer(uniforms, 0, frame.matrixAt(at));

    const encoder = device.createCommandEncoder();
    const pass = encoder.beginRenderPass({
      colorAttachments: [{ view: frame.color.createView(), loadOp: 'load', storeOp: 'store' }],
      depthStencilAttachment: { view: frame.depth!.createView(), depthLoadOp: 'load', depthStoreOp: 'store' },
    });

    pass.setPipeline(pipeline);
    pass.setBindGroup(0, group);
    pass.setVertexBuffer(0, vertices);
    pass.draw(3);
    pass.end();
    device.queue.submit([encoder.finish()]);
  },
  onRemove() {
    vertices.destroy();
    uniforms.destroy();
  },
});
```

## Your own WebGL

`renderCanvas(frame)` draws with a context of your own, a WebGL2 library or GLSL shaders, into a canvas of yours and
returns it: the map copies it before its frame and lays it at the layer's place. It is taken when the layer has no
`render`.

```ts
const canvas = document.createElement('canvas');
const gl = canvas.getContext('webgl2', { antialias: false, premultipliedAlpha: true })!;

map.addCustomLayer({
  renderingMode: '3d',
  renderCanvas(frame) {
    canvas.width = 2 * frame.width; // the color on the left half, the depth on the right ('3d')
    canvas.height = frame.height;
    const matrix = frame.matrixAt([2.4225, 48.8452]); // WebGL's clip depth (-1 to 1)
    gl.viewport(0, 0, frame.width, frame.height);
    // draw the color: premultiplied alpha, sRGB-encoded
    gl.viewport(frame.width, 0, frame.width, frame.height);
    // draw again, each fragment's depth packed: d = round(gl_FragCoord.z × 16777215),
    // vec4(mod(d, 256), mod(floor(d / 256), 256), floor(d / 65536), 255) / 255
    return canvas;
  },
});
```

- `frame.width` × `frame.height`: the size to draw at, in device pixels. The canvas is that size in `'2d'`, twice as
  wide in `'3d'`.
- `frame.matrixAt(lonLat, altitude)`: as `render`'s, in WebGL's clip depth (-1 to 1, three.js's `WebGLRenderer`'s), so
  that `gl_FragCoord.z` is the depth the map compares.
- In `'3d'`, the right half holds the depth of each pixel in 24 bits (red its low byte, green the next, blue the high
  one) and alpha 1 where something was drawn, 0 elsewhere. The map lays a pixel of the color only where it stands
  before the solid scene (the relief, the buildings, the 3D Tiles, the models). Draw without antialiasing there: a
  depth blended at an edge means nothing.
- Return `undefined` to draw nothing in that frame.

The copy costs a texture upload a frame (a few milliseconds on a large canvas through Firefox, less in Chrome):
WebGPU's `render` remains the light way where the map has a device.

## three.js

`isard/three` draws a three.js scene (three.js 0.171 or later, a peer dependency) laid out in metres around an anchor,
z up, at the layer's place, hidden by the solid scene standing before it. Through three's `WebGPURenderer` on the map's
device, or with `renderer: 'webgl'` through its `WebGLRenderer` in a canvas of its own, for GLSL materials
(`ShaderMaterial`, `onBeforeCompile`).

```ts
import { addThreeLayer } from 'isard/three';
import { HemisphereLight, type Intersection, Mesh, MeshLambertMaterial, Scene, TorusKnotGeometry } from 'three';

const anchor: [number, number] = [2.4225, 48.8452];
const scene = new Scene();
scene.add(new HemisphereLight(0xffffff, 0x8899aa, 1.6));
const knot = new Mesh(new TorusKnotGeometry(14, 4), new MeshLambertMaterial({ color: 0xe8553b }));
knot.position.set(0, 0, 60); // 60 m above the anchor
scene.add(knot);

const three = addThreeLayer(map, { scene, anchor });
// What is under a click, the map's features and the scene's objects alike: the nearest that shows
map.on('click', async ({ point }) => {
  const hit = await map.pickFeature(point);

  if (hit?.layer === three.layer) console.log((hit.object as Intersection).object);
});
// After a change of the scene: map.requestRender(); every frame for an animation
three.layer.remove();
```

Options: `altitude` of the anchor (metres above the ellipsoid), `renderingMode` (`'3d'` by default), `renderer`, `id`,
`before`. `three.camera` is three's camera, the map's at each frame. `map.pick` and `map.pickFeature` see the scene
where it shows, before the buildings and the relief behind it, hidden by those before it: the hit's `object` is three's
nearest `Intersection` there. `three.raycast(point, objects?)` gives every object under a screen point, the nearest
first, those hidden by the map's scene included.

On the WebGL path, the depth is drawn in a second pass with a material of its own (`scene.overrideMaterial`): a
material that moves its vertices in its shader hides the map where its geometry stood. The camera stays at the origin
with the view in its projection matrix: materials that depend on the eye's position (specular highlights,
`MeshStandardMaterial`'s reflections) need it set from the matrix's inverse; Lambert and basic materials do not.

<LiveExample slug="threejs" height="480px" />

For glTF models at positions, [`addModels`](./models) draws them in the engine, instanced and picked, without three.js.

## Effects over the frame

`map.addEffect({ wgsl, depth, ids, order, values })` draws the application's own pass over the whole frame once it is
drawn (the layers, the labels, the overlays' images): an outline from the scene's depth, a color grading, a fog, a
night or thermal look. The effects are drawn one after the other in their `order` (the lower first), each reading the
image of the one before (the frame's, for the first); the last draws into the canvas. Their WGSL goes through wgpu.

The WGSL defines `fn effect(p: vec2<f32>, uv: vec2<f32>) -> vec4<f32>`, the color of device pixel `p` (`uv` from 0 to
1 over the canvas, rows down), with these before it:

| | |
|---|---|
| `color_at(p: vec2<i32>)`, `color(uv)` | the frame so far, at a pixel or filtered |
| `depth_at(p)` | the scene's depth, 0 near to 1 far: the relief and the solid layers (with `depth: true`; 1 without, or where nothing solid stands) |
| `position_at(p)`, `distance_at(p)` | where the scene stands, metres from the view's center (x east, y south, z up), and from the eye |
| `layer_at(p)`, `feature_at(p)` | the layer drawn there (its `id`, 0 for none) and its feature's index (a hit's `index`, `0xffffffff` for none), with `ids: true` |
| `fx.values` | the application's numbers, `array<vec4<f32>, 12>` (`values`, `setValues`) |
| `fx.size` | the canvas in device pixels, the time in seconds, the pixel ratio |
| `view` | the frame's view (its matrix, its eye) |

The names prefixed `isard_` (and `ISARD_`) are the engine's: keep them out of your WGSL. So are the names of the table and
these, which the module declares before your code (one declared again is refused, with its name): `fx`, `unpack_depth`, `View`, `HIDDEN`, `CLIPPED`, `in_polygon`, `clipped`, `section`, `section_color`, `off_camera`, `picking`, `pick_color`, `latitude`, `expm1`, `conic_offset`, `project_up`, `vertical_at`, `depth_color`, `fragment_depth`, `BLEND_STEPS`, `ground_offset`, `in_triangle`, `Effect`, `effect_input`, `effect_depth`, `effect_sampler`, `effect_layers`, `effect_ids`, `effect_id_bytes`, `EffectOut`, `effect_vertex`, `effect_fragment`.

```ts
const outline = map.addEffect({
  depth: true,
  values: [0.1, 0.1, 0.15, 1],
  wgsl: `
fn effect(p: vec2<f32>, uv: vec2<f32>) -> vec4<f32> {
  let q = vec2<i32>(p);
  let d = distance_at(q);
  let jump = abs(distance_at(q + vec2<i32>(1, 0)) - d) + abs(distance_at(q + vec2<i32>(0, 1)) - d);
  let c = color_at(q);
  return vec4<f32>(mix(c.rgb, fx.values[0].rgb, smoothstep(0.02, 0.06, jump / max(d, 1.0))), c.a);
}`,
});
outline.setEnabled(false); // and back; outline.setValues([…]); outline.remove()
```

An effect is drawn once its WGSL compiled; one that does not is reported in the console and left out, the map drawn
without it. Each costs a pass over the whole canvas (some 1 to 2 ms of GPU a frame on a laptop's screen), and with
`depth`, the scene's depth drawn for it as the shadows draw it; a map without effects draws as before. An effect that
moves with the time (`fx.size.z`) asks for its frames (`map.requestRender()`). In React, `<Effect wgsl depth order
values enabled />`.

With `ids: true`, the layers are drawn once more each frame as the picking draws them, the whole canvas through: each
pixel's layer and feature, the selection outlined or tinted by its id. Every pickable layer is there (lines, circles,
buildings, models, 3D Tiles, point clouds, custom layers), and the fills, which the picking tests on the CPU: the
GeoJSON ones on flat ground and over the relief (their pixels' features found as their colors are, see
[fills](./features)), the vector tiles' on flat ground (over the relief, their outlines only). The pass costs as much as
the picking layers' draws.

```ts
const selected = map.addEffect({
  ids: true,
  wgsl: `
fn effect(p: vec2<f32>, uv: vec2<f32>) -> vec4<f32> {
  let q = vec2<i32>(p);
  let c = color_at(q);
  let inside = layer_at(q) == u32(fx.values[0].x) && feature_at(q) == u32(fx.values[0].y);
  return select(c, vec4<f32>(mix(c.rgb, vec3<f32>(1.0, 0.45, 0.1), 0.4), c.a), inside);
}`,
});
map.on('hoverfeature', ({ hit }) => selected.setValues(hit ? [hit.layer.id, hit.index] : [0, 0]));
```

