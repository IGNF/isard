/** A layer described by its type and options, as an application's configuration gives it, and the map adding it. */

import type { ExtrusionOptions } from '../layers/extrusions.ts';
import type { CircleOptions, FillOptions, LineOptions } from '../layers/features.ts';
import type { FlowOptions } from '../layers/flow.ts';
import type { GroundOptions } from '../layers/ground.ts';
import type { Layer } from '../layers/layers.ts';
import type { ModelOptions } from '../layers/models.ts';
import type { PointCloudOptions } from '../layers/pointclouds.ts';
import type { ShaderLayerOptions } from '../layers/shader.ts';
import type { SymbolOptions } from '../layers/symbols.ts';
import type { TreeOptions } from '../layers/trees.ts';
import type { VolumeOptions } from '../layers/volumes.ts';
import type { GeoMap } from '../map.ts';
import type { NetworkOptions, RasterOptions, Tiles3dOptions } from '../types.ts';

/** A layer by its type and the options of its `add…` method (`GeoMap.add`) */
export type LayerSpec<P = Record<string, unknown>> =
  | ({ type: 'lines' } & LineOptions<P>)
  | ({ type: 'circles' } & CircleOptions<P>)
  | ({ type: 'fills' } & FillOptions<P>)
  | ({ type: 'volumes' } & VolumeOptions<P>)
  | ({ type: 'symbols' } & SymbolOptions<P>)
  | ({ type: 'extrusions' } & ExtrusionOptions<P>)
  | ({ type: 'raster' } & RasterOptions)
  | ({ type: 'ground' } & GroundOptions)
  | ({ type: 'shader' } & ShaderLayerOptions)
  | ({ type: 'network' } & NetworkOptions)
  | ({ type: 'tiles3d' } & Tiles3dOptions)
  | ({ type: 'pointcloud' } & PointCloudOptions)
  | ({ type: 'models' } & ModelOptions)
  | ({ type: 'trees' } & TreeOptions<P>)
  | ({ type: 'flow' } & FlowOptions);

/** Adds the layer a description gives with the `add…` method of its type; an unknown type throws */
export const addSpec = <P = Record<string, unknown>>(map: GeoMap, spec: LayerSpec<P>): Layer => {
  switch (spec.type) {
    case 'lines':
      return map.addLines<P>(spec);
    case 'circles':
      return map.addCircles<P>(spec);
    case 'fills':
      return map.addFills<P>(spec);
    case 'volumes':
      return map.addVolumes<P>(spec);
    case 'symbols':
      return map.addSymbols<P>(spec);
    case 'extrusions':
      return map.addExtrusions<P>(spec);
    case 'raster':
      return map.addRaster(spec);
    case 'ground':
      return map.addGround(spec);
    case 'shader':
      return map.addShaderLayer(spec);
    case 'network':
      return map.addNetwork(spec);
    case 'tiles3d':
      return map.addTiles3d(spec);
    case 'pointcloud':
      return map.addPointCloud(spec);
    case 'models':
      return map.addModels(spec);
    case 'trees':
      return map.addTrees<P>(spec);
    case 'flow':
      return map.addFlow(spec);
    default: {
      // Only from an application's configuration, untyped: the cases above cover every type
      const { type }: { type?: unknown } = spec;

      throw new Error(`isard: no layer of type ${String(type)}`);
    }
  }
};
