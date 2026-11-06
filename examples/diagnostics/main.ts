/**
 * Diagnostics (#288): what a browser gives isard and how the map draws there, to compare browsers and machines. The
 * browser, the GPU adapter (its vendor, architecture, limits, features), then the orthophotos under PLAN IGN's vector
 * tiles (as Globe IGN) through WebGPU or the WebGL2 fallback, with the decoding workers or without; the renderer the
 * map took, its frames a second, the tiles loading, the GPU's errors. A report to copy and send.
 */
import { GeoMap, PLAN_STYLES, type StyleLayer } from 'isard';
import { element } from '../shared/page.ts';

/** The GPU's errors, from its device's making on (the engine's device, caught as it is asked for) */
const gpuErrors: string[] = [];
const request = typeof GPUAdapter === 'undefined' ? undefined : GPUAdapter.prototype.requestDevice;

if (request) {
  GPUAdapter.prototype.requestDevice = async function (descriptor) {
    const device = await request.call(this, descriptor);

    device.addEventListener('uncapturederror', (event) => {
      gpuErrors.push(String(event.error.message).slice(0, 300));
    });

    return device;
  };
}

/** What the browser's WebGPU adapter is, or why there is none */
const adapterReport = async (): Promise<Record<string, unknown>> => {
  if (!navigator.gpu) return { webgpu: 'none (navigator.gpu missing)' };

  const adapter = await navigator.gpu.requestAdapter();

  if (!adapter) return { webgpu: 'no adapter' };

  const { limits, info } = adapter;

  return {
    webgpu: 'adapter',
    vendor: info.vendor,
    architecture: info.architecture,
    description: info.description,
    features: [...adapter.features].sort(),
    limits: {
      maxTextureDimension2D: limits.maxTextureDimension2D,
      maxTextureArrayLayers: limits.maxTextureArrayLayers,
      maxBufferSize: limits.maxBufferSize,
      maxStorageBufferBindingSize: limits.maxStorageBufferBindingSize,
      maxUniformBufferBindingSize: limits.maxUniformBufferBindingSize,
      maxBindGroups: limits.maxBindGroups,
      maxSampledTexturesPerShaderStage: limits.maxSampledTexturesPerShaderStage,
    },
  };
};

/** PLAN IGN over the orthophotos: its lines, water and labels, not its land fills (as Globe IGN) */
const LEFT_OUT = ['bati_surf', 'oro_', 'routier_ponc', 'parcellaire'];
const overOrtho = (layer: StyleLayer) =>
  !LEFT_OUT.some((name) => layer['source-layer']?.includes(name)) &&
  layer.type !== 'background' &&
  (layer.type !== 'fill' || (layer['source-layer']?.includes('hydro') ?? false));

const renderer = element('renderer', HTMLSelectElement);
const workers = element('workers', HTMLInputElement);
const output = element('report');
const adapter = await adapterReport();
let map: GeoMap | undefined;
let frames = 0;

/** The report: the browser, the adapter, the map's state now */
const report = () => ({
  browser: navigator.userAgent,
  pixelRatio: devicePixelRatio,
  ...adapter,
  map: map && {
    renderer: map.renderer,
    asked: renderer.value,
    workers: workers.checked,
    camera: map.getCamera(),
    rasters: map.stats(),
  },
  framesLastSecond: frames,
  gpuErrors: gpuErrors.slice(0, 20),
});

/** The map made again with the options chosen */
const make = async () => {
  map?.destroy();

  const value = renderer.value;
  const chosen = value === 'webgpu' || value === 'webgl2' ? value : 'auto';

  map = await GeoMap.create(element('map'), {
    center: [4.8, 43.7],
    zoom: 10,
    pitch: 30,
    preset: 'ign-ortho-3d',
    renderer: chosen,
    // Without workers: everything decoded on the page's thread
    ...(workers.checked ? {} : { workers: false as const }),
  });

  const plan = map.vectorTiles({ style: PLAN_STYLES.standard });

  plan.vectors({ layers: overOrtho });
  plan.labels({ layers: overOrtho });
  map.on('render', () => {
    frames += 1;
  });
};

renderer.addEventListener('change', () => void make());
workers.addEventListener('change', () => void make());
element('copy').addEventListener('click', () => void navigator.clipboard.writeText(JSON.stringify(report(), null, 2)));
setInterval(() => {
  output.textContent = JSON.stringify(report(), null, 2);
  frames = 0;
}, 1000);
await make();
