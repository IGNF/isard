/**
 * three.js in the map: a custom layer renders a three.js scene with three's WebGPU renderer, on the map's GPUDevice, at
 * its place among the layers, in the '3d' mode: the IGN's BD TOPO buildings (Géoplateforme WFS), raised to their
 * height, hide the objects passing behind them. three renders into a target of its own, its depth first filled with
 * the scene's (`frame.depth`), and its color is copied into the layer's (`frame.color`). The scene is laid out in
 * metres around an anchor (x east, y north, z up); `frame.matrixAt(anchor)` is the camera's matrix for it, exact at any
 * zoom. Drawn on a browser with WebGPU only.
 *
 * As a web component: `<isard-map>` in the page (index.html), its simple options as attributes, the others its
 * `options`, the map awaited from it (`ready`).
 */

import { geoplateformeWfs, type LonLat } from 'isard';
import { defineIsardMap } from 'isard/element';
import * as THREE from 'three/webgpu';
import { element, mapElement } from '../../shared/page.ts';

const ANCHOR: LonLat = [2.4225, 48.8452];
// `?still`: the scene drawn at a fixed time, without animation (the visual tests)
const still = new URLSearchParams(location.search).has('still');

const view = mapElement();

view.options = {
  center: ANCHOR,
};
defineIsardMap();

const map = await view.ready;

const buildings = await geoplateformeWfs<{ hauteur: number | null }>(
  'BDTOPO_V3:batiment',
  [2.414, 48.84, 2.432, 48.851],
);
// Custom layers draw through WebGPU only: said when the map is on its WebGL2 fallback
element('webgl2').hidden = map.renderer !== 'webgl2';
map.addExtrusions({ data: buildings, height: (p) => p.hauteur ?? 6, color: '#d9d6cc' });

// The scene, in metres around the anchor: z up
const scene = new THREE.Scene();
scene.add(new THREE.HemisphereLight(0xffffff, 0x8899aa, 1.6));
const sun = new THREE.DirectionalLight(0xffffff, 2.2);
sun.position.set(0.5, -0.8, 1);
scene.add(sun);

// A knot hovering over the roofs
const knot = new THREE.Mesh(
  new THREE.TorusKnotGeometry(14, 4, 160, 20),
  new THREE.MeshLambertMaterial({ color: 0xe8553b }),
);
knot.position.set(0, 0, 60);
scene.add(knot);

// Cubes circling at street level: they pass behind the buildings
const ring = new THREE.Group();
const colors = [0x2f7de1, 0x2bb673, 0xf2b134, 0x8e5bd6, 0x1fb5c4, 0xe0457b];
colors.forEach((color, i) => {
  const cube = new THREE.Mesh(new THREE.BoxGeometry(14, 14, 14), new THREE.MeshLambertMaterial({ color }));
  const angle = (i / colors.length) * Math.PI * 2;

  cube.position.set(Math.cos(angle) * 140, Math.sin(angle) * 140, 12);
  ring.add(cube);
});
scene.add(ring);

// A balloon bobbing between the buildings, 200 m to the north-east
const balloon = new THREE.Mesh(
  new THREE.SphereGeometry(10, 32, 16),
  new THREE.MeshLambertMaterial({ color: 0xffd23f }),
);
balloon.position.set(140, 160, 25);
scene.add(balloon);

const camera = new THREE.Camera();

// Its projection the map's (`frame.matrixAt`), already in WebGPU's clip depth: three leaves it as it is
camera.coordinateSystem = THREE.WebGPUCoordinateSystem;
let renderer: THREE.WebGPURenderer | undefined;
let target: THREE.RenderTarget | undefined;

/** The GPUTexture three made for one of its textures (its backend's) */
const gpuTexture = (texture: THREE.Texture): GPUTexture =>
  (renderer as unknown as { backend: { get(t: THREE.Texture): { texture: GPUTexture } } }).backend.get(texture).texture;

/** three's target at the canvas's size: a color, and a depth of the layer's format (`depth32float`) */
const targetOf = (width: number, height: number): THREE.RenderTarget => {
  if (target?.width === width && target.height === height) return target;
  target?.dispose();
  target = new THREE.RenderTarget(width, height, {
    type: THREE.UnsignedByteType,
    depthTexture: new THREE.DepthTexture(width, height, THREE.FloatType),
  });
  // Its colors encoded as the canvas's (sRGB) when written: copied as they are into the layer's
  target.texture.colorSpace = THREE.SRGBColorSpace;
  renderer?.initRenderTarget(target);

  return target;
};

map.addCustomLayer({
  id: 'three',
  renderingMode: '3d',
  onAdd(device) {
    // On the map's device; drawn once initialized (asynchronous)
    const made = new THREE.WebGPURenderer({ device, antialias: false });

    made.autoClear = false;
    made.setClearColor(0x000000, 0);
    void made.init().then(() => {
      renderer = made;
      map.requestRender();
    });
  },
  render(device, frame) {
    if (!renderer || !frame.depth) return;

    const t = still ? 2 : performance.now() / 1000;

    knot.rotation.set(t * 0.6, 0, t * 0.9);
    ring.rotation.z = t * 0.25;
    ring.children.forEach((cube) => {
      cube.rotation.set(t, t * 0.7, 0);
    });
    balloon.position.z = 25 + Math.sin(t * 1.5) * 6;
    // The camera's matrix for the scene's frame (WebGPU's clip depth, as three's WebGPU renderer takes it)
    camera.projectionMatrix.fromArray(frame.matrixAt(ANCHOR));
    camera.projectionMatrixInverse.copy(camera.projectionMatrix).invert();

    const own = targetOf(frame.width, frame.height);
    const size = [frame.width, frame.height];

    // The scene's depth into three's: the buildings hide what passes behind them
    const before = device.createCommandEncoder();

    before.copyTextureToTexture(
      { texture: frame.depth },
      { texture: gpuTexture(own.depthTexture as THREE.Texture) },
      size,
    );
    device.queue.submit([before.finish()]);
    renderer.setRenderTarget(own);
    renderer.clearColor();
    renderer.render(scene, camera);

    // What three drew into the layer's color
    const after = device.createCommandEncoder();

    after.copyTextureToTexture({ texture: gpuTexture(own.texture) }, { texture: frame.color }, size);
    device.queue.submit([after.finish()]);
  },
  onRemove() {
    target?.dispose();
    renderer?.dispose();
    renderer = undefined;
    target = undefined;
  },
});

// Animated: a frame asked for every frame
const tick = () => {
  map.requestRender();
  requestAnimationFrame(tick);
};
if (!still) requestAnimationFrame(tick);
