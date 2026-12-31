/**
 * A three.js scene in the map (`isard/three`, three.js a peer dependency): drawn at its place among the layers in
 * every frame, its camera the map's, hidden by the relief and the 3D layers standing before it. three's
 * `WebGPURenderer` on the map's device; with `renderer: 'webgl'` (GLSL materials: `ShaderMaterial`,
 * `onBeforeCompile`), three's `WebGLRenderer` in a canvas of its own that the map copies.
 */

import {
  type Camera,
  type Intersection,
  type Matrix4,
  type Object3D,
  Raycaster,
  type Scene,
  ShaderMaterial,
  Camera as ThreeCamera,
  Vector3,
  WebGLCoordinateSystem,
  WebGLRenderer,
  WebGPUCoordinateSystem,
} from 'three';
import type { RenderTarget, Texture, WebGPURenderer } from 'three/webgpu';
import type { CustomLayer, CustomLayerInterface } from './layers/custom.ts';
import type { Layer } from './layers/layers.ts';
import type { GeoMap } from './map.ts';
import type { LonLat, Point } from './types.ts';
import { report } from './util/report.ts';

/** A three.js scene in the map (`addThreeLayer`) */
export interface ThreeLayerOptions {
  /** The scene, in metres around `anchor`: x east, y north, z up */
  scene: Scene;
  anchor: LonLat;
  /** The anchor's altitude, in metres above the ellipsoid (0 by default) */
  altitude?: number;
  /** `'3d'` (the default): hidden by the solid scene standing before it; `'2d'`: drawn over what is under it */
  renderingMode?: '2d' | '3d';
  /** three's renderer: `'webgpu'` (the default, on the map's device) or `'webgl'` (for GLSL materials, in a canvas
   * the map copies) */
  renderer?: 'webgpu' | 'webgl';
  /** A name for the application */
  id?: string;
  /** Drawn under this layer */
  before?: Layer;
  /** Shown (default true); `layer.setVisible` after */
  visible?: boolean;
}

/** A three.js scene drawn in the map (`addThreeLayer`) */
export interface ThreeLayer {
  /** The map's layer: `layer.remove()` takes the scene out */
  readonly layer: CustomLayer;
  /** three's camera, the map's at each frame (its projection matrix, the view in it) */
  readonly camera: Camera;
  /** The scene's objects under a screen point (CSS pixels) as last drawn, the nearest first (three's `Raycaster`;
   * those hidden by the map's scene included). `map.pickFeature` gives the nearest where it shows, before the map's
   * own features: its `object` */
  raycast(point: Point, objects?: Object3D[]): Intersection[];
}

/** The depth of each pixel packed in 24 bits (red its low byte), alpha 1: the right half of the canvas (`'3d'`) */
const packDepth = (): ShaderMaterial =>
  new ShaderMaterial({
    vertexShader: 'void main() { gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0); }',
    fragmentShader: `void main() {
  float d = floor(gl_FragCoord.z * 16777215.0 + 0.5);
  gl_FragColor = vec4(mod(d, 256.0), mod(floor(d / 256.0), 256.0), floor(d / 65536.0), 255.0) / 255.0;
}`,
  });

/** three's WebGPU backend, which holds the `GPUTexture` of each of its textures */
interface Backend {
  get(texture: Texture): { texture?: GPUTexture };
}

const hasBackend = (renderer: object): renderer is { backend: Backend } =>
  'backend' in renderer && typeof renderer.backend === 'object' && renderer.backend !== null;

/** The `GPUTexture` three made for one of its textures */
const gpuTexture = (renderer: WebGPURenderer, texture: Texture): GPUTexture | undefined =>
  hasBackend(renderer) ? renderer.backend.get(texture).texture : undefined;

/**
 * Adds a three.js scene to the map (see `ThreeLayerOptions`): drawn in every frame the map draws (`map.requestRender()`
 * after changing it, every frame for an animation). Its renderer is made once the layer is added (three's
 * `WebGPURenderer` loaded then, asynchronously), the scene drawn from the frame after.
 */
export const addThreeLayer = (map: GeoMap, options: ThreeLayerOptions): ThreeLayer => {
  const { scene, anchor, altitude = 0, renderingMode = '3d' } = options;
  const depth = renderingMode === '3d';
  const camera = new ThreeCamera();
  /** The matrix last drawn with and the near plane's clip depth in it (-1 in WebGL's, 0 in WebGPU's), for `raycast` */
  let last: { matrix: Matrix4; near: number } | undefined;
  /** WebGPU: three's module and renderer on the map's device once initialized, its target at the canvas's size */
  let webgpu: typeof import('three/webgpu') | undefined;
  let gpu: WebGPURenderer | undefined;
  let target: RenderTarget | undefined;
  /** WebGL: three's renderer in a canvas of its own, and the material drawing the depth */
  let gl: WebGLRenderer | undefined;
  let packing: ShaderMaterial | undefined;
  /** Counts its additions to an engine and its removals: a renderer ready after another is not kept */
  let additions = 0;

  const cameraAt = (matrix: Float32Array, near: number) => {
    camera.projectionMatrix.fromArray(matrix);
    camera.projectionMatrixInverse.copy(camera.projectionMatrix).invert();
    last = { matrix: camera.projectionMatrix.clone(), near };
  };

  /** three's target at the canvas's size: a color, and a depth of the layer's format (`depth32float`) */
  const targetOf = (three: typeof import('three/webgpu'), renderer: WebGPURenderer, width: number, height: number) => {
    if (target?.width === width && target.height === height) return target;
    target?.dispose();
    target = new three.RenderTarget(width, height, {
      type: three.UnsignedByteType,
      depthTexture: new three.DepthTexture(width, height, three.FloatType),
    });
    // Its colors encoded as the canvas's (sRGB) when written: copied as they are into the layer's
    target.texture.colorSpace = three.SRGBColorSpace;
    renderer.initRenderTarget(target);

    return target;
  };

  const raycaster = new Raycaster();
  const raycast = (point: Point, objects: Object3D[] = [scene]): Intersection[] => {
    if (!last) return [];

    const canvas = map.getCanvas();
    const [x, y] = [(point[0] / canvas.clientWidth) * 2 - 1, 1 - (point[1] / canvas.clientHeight) * 2];
    const inverse = last.matrix.clone().invert();
    const from = new Vector3(x, y, last.near).applyMatrix4(inverse);
    const to = new Vector3(x, y, 1).applyMatrix4(inverse);

    raycaster.set(from, to.sub(from).normalize());
    // Read by the objects sized on the screen (`Sprite`, `Line2`)
    raycaster.camera = camera;

    return raycaster.intersectObjects(objects, true);
  };

  const implementation: CustomLayerInterface = {
    // Picked where its objects show (`map.pickFeature`): the nearest object there
    pick: (point) => raycast(point)[0],
    ...(options.id === undefined ? {} : { id: options.id }),
    renderingMode,
    onAdd(device) {
      if (!device) {
        const canvas = document.createElement('canvas');

        camera.coordinateSystem = WebGLCoordinateSystem;
        gl = new WebGLRenderer({ canvas, antialias: false, alpha: true, premultipliedAlpha: true });
        gl.autoClear = false;
        gl.setClearColor(0x000000, 0);
        packing = depth ? packDepth() : undefined;

        return;
      }
      camera.coordinateSystem = WebGPUCoordinateSystem;
      // On the map's device; drawn once initialized (asynchronous), three's WebGPU renderer loaded then
      additions += 1;

      const addition = additions;
      const load = async () => {
        const three = await import('three/webgpu');

        if (addition !== additions) return;

        const made = new three.WebGPURenderer({ device, antialias: false });

        made.autoClear = false;
        made.setClearColor(0x000000, 0);
        await made.init();
        // Removed, or on another device, meanwhile
        if (addition !== additions) {
          made.dispose();

          return;
        }
        webgpu = three;
        gpu = made;
        map.requestRender();
      };

      load().catch(report);
    },
    ...(options.renderer === 'webgl'
      ? {}
      : {
          render(device, frame) {
            if (!gpu || !webgpu) return;
            cameraAt(frame.matrixAt(anchor, altitude), 0);

            const own = targetOf(webgpu, gpu, frame.width, frame.height);
            const size = [frame.width, frame.height];
            const color = gpuTexture(gpu, own.texture);
            const ownDepth = own.depthTexture && gpuTexture(gpu, own.depthTexture);

            // The scene's depth into three's: the relief and the 3D layers hide what passes behind them
            if (frame.depth && ownDepth) {
              const before = device.createCommandEncoder();

              before.copyTextureToTexture({ texture: frame.depth }, { texture: ownDepth }, size);
              device.queue.submit([before.finish()]);
            }
            gpu.setRenderTarget(own);
            if (frame.depth && ownDepth) gpu.clearColor();
            else gpu.clear();
            gpu.render(scene, camera);
            if (!color) return;

            // What three drew into the layer's color, and its depth into the layer's: the map's picking finds the scene
            // where it drew, at its depth
            const after = device.createCommandEncoder();

            after.copyTextureToTexture({ texture: color }, { texture: frame.color }, size);
            if (frame.depth && ownDepth)
              after.copyTextureToTexture({ texture: ownDepth }, { texture: frame.depth }, size);
            device.queue.submit([after.finish()]);
          },
        }),
    renderCanvas(frame) {
      if (!gl) return undefined;

      const { width, height } = frame;
      const canvas = gl.domElement;
      const full = depth ? 2 * width : width;

      if (canvas.width !== full || canvas.height !== height) gl.setSize(full, height, false);
      cameraAt(frame.matrixAt(anchor, altitude), -1);
      gl.setViewport(0, 0, full, height);
      gl.clear();
      // The color on the left, the depth on the right
      gl.setViewport(0, 0, width, height);
      gl.render(scene, camera);
      if (packing) {
        const material = scene.overrideMaterial;

        scene.overrideMaterial = packing;
        gl.setViewport(width, 0, width, height);
        gl.render(scene, camera);
        scene.overrideMaterial = material;
      }

      return canvas;
    },
    onRemove() {
      additions += 1;
      target?.dispose();
      gpu?.dispose();
      gl?.dispose();
      // Not lost by `dispose`: a page has few WebGL contexts, the oldest lost for a new one
      gl?.forceContextLoss();
      packing?.dispose();
      target = undefined;
      webgpu = undefined;
      gpu = undefined;
      gl = undefined;
      packing = undefined;
    },
  };
  const layer = map.addCustomLayer(implementation, {
    ...(options.before && { before: options.before }),
    visible: options.visible ?? true,
  });

  return { layer, camera, raycast };
};
