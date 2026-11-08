/**
 * three.js in the map, in React: a `<CustomLayer>` renders a three.js scene with three's WebGPU renderer, on the map's
 * GPUDevice, at its place among the layers, in the '3d' mode: the IGN's BD TOPO buildings (Géoplateforme WFS), raised
 * to their height, hide the objects passing behind them. three renders into a target of its own, its depth first
 * filled with the scene's (`frame.depth`), and its color is copied into the layer's (`frame.color`). The scene is laid
 * out in metres around an anchor (x east, y north, z up); `frame.matrixAt(anchor)` is the camera's matrix for it, exact
 * at any zoom. Drawn on a browser with WebGPU only.
 */
import type { CustomLayerInterface, GeoMap, LonLat } from 'isard';
import { CustomLayer, IsardMap, Layer, useFrame, useMap, useSource, wfs } from 'isard/react';
import { useState } from 'react';
import { createRoot } from 'react-dom/client';
import * as THREE from 'three/webgpu';
import { element } from '../../shared/page.ts';

const ANCHOR: LonLat = [2.4225, 48.8452];
// `?still`: the scene drawn at a fixed time, without animation (the visual tests)
const still = new URLSearchParams(location.search).has('still');

type Building = { hauteur: number | null };
const height = (p: Building) => p.hauteur ?? 6;

/** The scene, in metres around the anchor (z up), and how it moves at a time in seconds */
const makeScene = () => {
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

  const animate = (t: number) => {
    knot.rotation.set(t * 0.6, 0, t * 0.9);
    ring.rotation.z = t * 0.25;
    ring.children.forEach((cube) => {
      cube.rotation.set(t, t * 0.7, 0);
    });
    balloon.position.z = 25 + Math.sin(t * 1.5) * 6;
  };

  return { scene, animate };
};

/** The three.js scene as a custom layer: three renders into its own target on the map's device, the scene's depth
 * copied into it first, its color into the layer's after */
const threeLayer = (): CustomLayerInterface => {
  const { scene, animate } = makeScene();
  const camera = new THREE.Camera();

  // Its projection the map's (`frame.matrixAt`), already in WebGPU's clip depth: three leaves it as it is
  camera.coordinateSystem = THREE.WebGPUCoordinateSystem;
  const state: { renderer?: THREE.WebGPURenderer; target?: THREE.RenderTarget } = {};
  /** The GPUTexture three made for one of its textures (its backend's) */
  const gpuTexture = (texture: THREE.Texture): GPUTexture =>
    (state.renderer as unknown as { backend: { get(t: THREE.Texture): { texture: GPUTexture } } }).backend.get(texture)
      .texture;
  /** three's target at the canvas's size: a color, and a depth of the layer's format (`depth32float`) */
  const targetOf = (width: number, height: number): THREE.RenderTarget => {
    if (state.target?.width === width && state.target.height === height) return state.target;
    state.target?.dispose();
    state.target = new THREE.RenderTarget(width, height, {
      type: THREE.UnsignedByteType,
      depthTexture: new THREE.DepthTexture(width, height, THREE.FloatType),
    });
    // Its colors encoded as the canvas's (sRGB) when written: copied as they are into the layer's
    state.target.texture.colorSpace = THREE.SRGBColorSpace;
    state.renderer?.initRenderTarget(state.target);

    return state.target;
  };

  return {
    id: 'three',
    renderingMode: '3d',
    onAdd: (device, map) => {
      // On the map's device; drawn once initialized (asynchronous)
      const made = new THREE.WebGPURenderer({ device, antialias: false });

      made.autoClear = false;
      made.setClearColor(0x000000, 0);
      void made.init().then(() => {
        state.renderer = made;
        map.requestRender();
      });
    },
    render: (device, frame) => {
      const { renderer } = state;

      if (!renderer || !frame.depth) return;
      animate(still ? 2 : performance.now() / 1000);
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
    onRemove: () => {
      state.target?.dispose();
      void state.renderer?.dispose();
      delete state.renderer;
      delete state.target;
    },
  };
};

const THREE_LAYER = threeLayer();

/** Animated: a frame asked of the map around for every frame, until unmounted */
const Animate = () => {
  const map = useMap();

  // A frame asked each frame while mounted, for the scene's animation (unless `?still`)
  useFrame(() => {
    if (!still) map?.requestRender();
  });

  return null;
};

const App = () => {
  const [map, setMap] = useState<GeoMap>();
  // The BD TOPO buildings of the box, fetched once
  const buildings = useSource(wfs<Building>('BDTOPO_V3:batiment', [2.414, 48.84, 2.432, 48.851]));

  return (
    <>
      <IsardMap
        id="map"
        center={ANCHOR}
        zoom={16.6}
        pitch={60}
        bearing={-25}
        basemap="ign-plan-grey-vector"
        projection="mercator"
        onLoad={setMap}
      >
        {buildings && <Layer type="extrusions" data={buildings} height={height} color="#d9d6cc" />}
        {/* After the buildings, as in the TypeScript example: drawn above them in the order of the layers */}
        {buildings && <CustomLayer layer={THREE_LAYER} order={1} />}
        {buildings && <Animate />}
      </IsardMap>
      <div className="panel">
        <h1>three.js in the map</h1>
        <p>
          A custom layer draws a three.js scene in the map's frame, with its depth: the BD TOPO buildings hide the
          objects that pass behind them, and the objects hide the buildings.
        </p>
        {/* Custom layers draw through WebGPU only: said when the map is on its WebGL2 fallback */}
        {map?.renderer === 'webgl2' && (
          <p className="note">
            This browser has no WebGPU: the map draws through WebGL2, where custom layers are not drawn. To turn WebGPU
            on: in Chrome on Linux, chrome://flags/#enable-vulkan; in Firefox, dom.webgpu.enabled in about:config; then
            relaunch.
          </p>
        )}
      </div>
    </>
  );
};

createRoot(element('root')).render(<App />);
