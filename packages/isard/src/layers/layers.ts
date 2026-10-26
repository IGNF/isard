/**
 * Handles of the layers added to a map. Each one keeps what it needs to be created again: after a WebGL context loss,
 * the map recreates its engine and every layer in order, with the same handle (its id is updated). Also the page's
 * own 3D content: custom layers (its WebGL code called in every frame) and glTF models drawn at positions.
 */

export { type CustomFrame, CustomLayer, type CustomLayerInterface, type CustomMatrix } from './custom.ts';
export { GroundLayer, type GroundOptions, type GroundTexture } from './ground.ts';
export { Layer } from './layer.ts';
export { instanceNumbers, type ModelInstance, ModelLayer, type ModelOptions } from './models.ts';
export { NetworkLayer } from './network.ts';
export { RasterLayer } from './raster.ts';
export { Tiles3dLayer } from './tiles3d.ts';
