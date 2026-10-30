# Custom layers

Your own WebGPU drawing in the map's frame, at its place among the layers: raw WebGPU, three.js's WebGPU renderer or
any library that can draw with an existing `GPUDevice`. As MapLibre's custom layers, with the matrices to put it
exactly on the map. In Python, this needs page-side code: see `js()` in [The whole API](../python/api).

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

On a browser without WebGPU (the map then draws through its WebGL2 fallback), custom layers are not drawn: the console
says so once.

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

The map is busy drawing while `render` runs: read the frame, not the map (`map.getCamera()` is the one exception,
which gives the frame's camera); change layers or the camera in a `render` event listener or later. An error thrown by
`render` is reported in the console and the frame goes on.

## Lifecycle

`onAdd(device, map)` runs when the layer is added, and again on the device of a new engine when the GPU was lost and
given back (its objects were lost with the old one: create them again). `onRemove(device, map)` runs when the layer is
removed or the map destroyed.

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

## three.js

A three.js scene laid out in metres around an anchor, z up, drawn by three's WebGPU renderer on the map's device into
a target of its own: the scene's depth copied into its depth first (the buildings hide what passes behind them), its
color copied into the layer's after.

```ts
import * as THREE from 'three/webgpu';

const anchor: [number, number] = [2.4225, 48.8452];
const scene = new THREE.Scene();
scene.add(new THREE.HemisphereLight(0xffffff, 0x8899aa, 1.6));
const knot = new THREE.Mesh(new THREE.TorusKnotGeometry(14, 4), new THREE.MeshLambertMaterial({ color: 0xe8553b }));
knot.position.set(0, 0, 60); // 60 m above the anchor
scene.add(knot);
const camera = new THREE.Camera();
camera.coordinateSystem = THREE.WebGPUCoordinateSystem; // the map's matrix as it is
let renderer: THREE.WebGPURenderer | undefined;
let target: THREE.RenderTarget | undefined;
// The GPUTexture three made for one of its textures
const gpuTexture = (texture: THREE.Texture): GPUTexture => (renderer as any).backend.get(texture).texture;

map.addCustomLayer({
  renderingMode: '3d',
  onAdd(device) {
    const made = new THREE.WebGPURenderer({ device });
    made.autoClear = false;
    made.setClearColor(0x000000, 0);
    made.init().then(() => {
      renderer = made;
      map.requestRender();
    });
  },
  render(device, frame) {
    if (!renderer || !frame.depth) return;
    if (target?.width !== frame.width || target.height !== frame.height) {
      target?.dispose();
      target = new THREE.RenderTarget(frame.width, frame.height, {
        depthTexture: new THREE.DepthTexture(frame.width, frame.height, THREE.FloatType), // depth32float
      });
      target.texture.colorSpace = THREE.SRGBColorSpace; // the canvas's encoding
      renderer.initRenderTarget(target);
    }
    camera.projectionMatrix.fromArray(frame.matrixAt(anchor));
    camera.projectionMatrixInverse.copy(camera.projectionMatrix).invert();

    const size = [frame.width, frame.height];
    const before = device.createCommandEncoder();
    before.copyTextureToTexture({ texture: frame.depth }, { texture: gpuTexture(target.depthTexture!) }, size);
    device.queue.submit([before.finish()]);
    renderer.setRenderTarget(target);
    renderer.clearColor();
    renderer.render(scene, camera);
    const after = device.createCommandEncoder();
    after.copyTextureToTexture({ texture: gpuTexture(target.texture) }, { texture: frame.color }, size);
    device.queue.submit([after.finish()]);
  },
  onRemove() {
    target?.dispose();
    renderer?.dispose();
  },
});
```

The camera stays at the origin with the view in its projection matrix: materials that depend on the eye's position
(specular highlights, `MeshStandardMaterial`'s reflections) need it set from the matrix's inverse; Lambert and basic
materials do not. The map's picking does not see a custom layer's objects.

<LiveExample slug="threejs" height="480px" />

For glTF models at positions, [`addModels`](./models) draws them in the engine, instanced and picked, without three.js.
