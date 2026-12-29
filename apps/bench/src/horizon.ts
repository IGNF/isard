/**
 * Horizon (Siradel: C++ in WebAssembly, WebGL 2) running the benchmark's relief scene. Its 3D Tiles are 1.0
 * only (Bâtiments 3D, 1.1, refused), it requests no tile of the Lille mesh (no error said) and it reads no COPC: the
 * other scenes are kept here to look at, not in the runs. Horizon tells no loading state, so the view is loaded when
 * neither the page nor its threads have downloaded anything for a second (`network.ts`), and its first image when a tile
 * of the ortho has arrived.
 */
import './network.ts';
import { HrzApi } from '@siradel-oss/horizon-api';
import { HrzCoreBackend } from '@siradel-oss/horizon-core';
import { version } from '@siradel-oss/horizon-core/package.json';
import { HrzProtocol } from '@siradel-oss/horizon-protocol';
import { countGpuMemory } from './gpu-memory.ts';
import { answeredSome, downloading, networkIdle } from './network.ts';
import { benchmark, FOV, LILLE_MESH, ORTHO, type Pose, SSE, scenario } from './scenario.ts';
import { BUILDINGS } from './scenes.ts';

const container = document.getElementById('view');
if (!(container instanceof HTMLDivElement)) throw new Error('#view missing');

countGpuMemory();

const name = scenario();
if (name !== 'tiles3d' && name !== 'buildings' && name !== 'relief') throw new Error(`Horizon: no ${name} scene`);

const canvas = document.createElement('canvas');
canvas.id = 'horizon';
canvas.style.cssText = 'width: 100%; height: 100%; display: block';
container.append(canvas);

/** The engine started, its API once it says it is ready */
const start = (): Promise<HrzApi.AsyncApi> =>
  new Promise((resolve, reject) => {
    const options = HrzProtocol.ViewerOptions.create();

    options.showLoadingScreen = false;
    // The runtime's files beside the page's bundle, copied there by the build; its threads start from
    // horizon-worker.js, which counts their downloads
    const runtime = (file: string): string => (file === 'hrz_core.js' ? 'horizon-worker.js' : `dist/horizon/${file}`);

    HrzCoreBackend.init(canvas, runtime, options, (backend, status) => {
      if (status !== HrzProtocol.ViewerInitStatus.INIT_SUCCESS || !backend) {
        reject(new Error(`Horizon failed to start (${status})`));

        return;
      }

      const api = new HrzApi.AsyncApi(backend);
      const waiting = setInterval(async () => {
        const { messages } = await api.MessageQueueService.dequeueMessages({ maxMessageCount: 100 });

        if (messages.some((message) => message.viewerReady)) {
          clearInterval(waiting);
          resolve(api);
        }
      }, 50);
    });
  });

const api = await start();

// Same vertical field of view as the other engines, its other camera settings kept
const cameraSettings = HrzApi.CameraSettingsPathBuilder.create(HrzProtocol.CameraIndex.CAMERA_0);

cameraSettings.set(api, { ...(await cameraSettings.get(api)).toJSON(), fovy: FOV });

/** A raster of the WMTS of the Géoplateforme, by its layer */
const wmts = (layer: string, sourceFormat: string, format: HrzProtocol.ImageFormat) => ({
  provider: {
    wmts: {
      url: `${ORTHO.url}?SERVICE=WMTS&REQUEST=GetCapabilities`,
      layerIdentifier: layer,
      sourceImageFormat: sourceFormat,
      imageFormat: format,
      missingTilePolicy: HrzProtocol.MissingTilePolicy.USE_LOWER_RESOLUTION,
    },
  },
  sampling: {
    filtering: HrzProtocol.TextureFiltering.BILINEAR,
    alphaChannelUsage: HrzProtocol.AlphaChannelUsage.IGNORE_ALPHA_CHANNEL,
    nodataHandling: HrzProtocol.NodataHandling.IGNORE_NODATA,
  },
  blending: { opacity: 1 },
  displayBounds: { east: 180, north: 90, south: -90, west: -180 },
});

const ortho = await api.LayerService.createLayer({ name: 'ortho', type: HrzProtocol.LayerType.IMAGERY_RASTER });

HrzApi.ImageryRasterLayerPathBuilder.create(ortho).set(
  api,
  HrzProtocol.ImageryRasterLayer.create({
    raster: wmts(ORTHO.layer, ORTHO.format, HrzProtocol.ImageFormat.SRGBA_8),
    visible: true,
    sceneViews: { bits: 1 },
  }),
);

// The RGE ALTI as iTowns reads it, 32-bit floats of the WMTS (isard reads the same grid through the WMS): under the
// buildings and alone, flat under the Lille mesh as in the other engines
if (name !== 'tiles3d') {
  const dtm = await api.LayerService.createLayer({ name: 'relief', type: HrzProtocol.LayerType.DTM_RASTER });

  HrzApi.DtmRasterLayerPathBuilder.create(dtm).set(
    api,
    HrzProtocol.DtmRasterLayer.create({
      raster: wmts('ELEVATION.ELEVATIONGRIDCOVERAGE.HIGHRES', 'image/x-bil;bits=32', HrzProtocol.ImageFormat.R_F32),
      visible: true,
    }),
  );
}

// The scene's 3D Tiles, at the same screen-space error as the other engines (Bâtiments 3D's own in isard: 16)
if (name !== 'relief') {
  const tiles = await api.LayerService.createLayer({ name, type: HrzProtocol.LayerType.THREE_D_TILES });

  HrzApi.ThreeDTilesLayerPathBuilder.create(tiles).set(
    api,
    HrzProtocol.ThreeDTilesLayer.create({
      url: name === 'tiles3d' ? LILLE_MESH : BUILDINGS,
      maxScreenSpaceError: name === 'tiles3d' ? SSE : 16,
      visible: true,
      sceneViews: { bits: 1 },
    }),
  );
}

const radians = (degrees: number): number => (degrees * Math.PI) / 180;

const setPose = (pose: Pose): void => {
  void api.CameraService.setFixedTarget({
    cameraIndex: HrzProtocol.CameraIndex.CAMERA_0,
    angularViewpoint: {
      target: { latitude: pose.lat, longitude: pose.lon, altitude: 0 },
      bearing: radians(pose.heading),
      tilt: radians(pose.tilt),
      distance: pose.range,
    },
    minDistance: 0,
    maxDistance: 1e8,
    minTilt: 0,
    maxTilt: Math.PI / 2,
    goToAnimation: { duration: 0 },
    // The target on the ground, as the other engines put it
    altitudeMode: HrzProtocol.AltitudeMode.RELATIVE_TO_TERRAIN,
  });
};

// For inspection from the console
Object.assign(window, { bench: { api } });

await benchmark({
  name: `Horizon ${version}`,
  setPose,
  // The ground and the mesh load through the same requests: both settled together
  idle: () => {
    const quiet = networkIdle();

    return { ground: quiet, mesh: quiet };
  },
  shown: () => answeredSome(ORTHO.layer),
  // Horizon does not count its tiles drawn
  meshTiles: () => 0,
  info: () => `${downloading()} requests in flight (Horizon tells no loading state: the network's quiet)`,
});
