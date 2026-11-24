// Made by `bun run api` from crates/engine/data/api.json (crates/engine/src/public): not to edit
/** The declared feature layers as components: `<Circles data={…} color="…" />` is `<Layer type="circles" …>` */

import type { ReactNode } from 'react';
import { Layer, type LayerProps } from './Layer.tsx';

/** Lines from GeoJSON (line strings, and polygon outlines), styled per feature (`<Layer type="lines">`) */
export const Lines = <P = Record<string, unknown>>(props: Omit<LayerProps<P, 'lines'>, 'type'>): ReactNode => (
  <Layer<P, 'lines'> {...(props as LayerProps<P, 'lines'>)} type="lines" />
);

/** Discs from GeoJSON points, styled per feature (`<Layer type="circles">`) */
export const Circles = <P = Record<string, unknown>>(props: Omit<LayerProps<P, 'circles'>, 'type'>): ReactNode => (
  <Layer<P, 'circles'> {...(props as LayerProps<P, 'circles'>)} type="circles" />
);

/** Filled polygons from GeoJSON (holes included), styled per feature; over the relief they lie on the ground (`<Layer type="fills">`) */
export const Fills = <P = Record<string, unknown>>(props: Omit<LayerProps<P, 'fills'>, 'type'>): ReactNode => (
  <Layer<P, 'fills'> {...(props as LayerProps<P, 'fills'>)} type="fills" />
);
