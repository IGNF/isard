// Made by `bun run api` from the Rust declarations (scripts/build/api.json): not to edit
/** The declared feature layers as components: `<Circles data={…} color="…" />` is `<Layer type="circles" …>` */

import type { ReactNode } from 'react';
import { Layer, type LayerProps } from './Layer.tsx';

/** Discs from GeoJSON points, styled per feature (`<Layer type="circles">`) */
export const Circles = <P = Record<string, unknown>>(props: Omit<LayerProps<P, 'circles'>, 'type'>): ReactNode => {
  const all: LayerProps<P, 'circles'> = { ...props, type: 'circles' };

  return <Layer<P, 'circles'> {...all} />;
};

/** Filled polygons from GeoJSON (holes included), styled per feature; over the relief they lie on the ground (`<Layer type="fills">`) */
export const Fills = <P = Record<string, unknown>>(props: Omit<LayerProps<P, 'fills'>, 'type'>): ReactNode => {
  const all: LayerProps<P, 'fills'> = { ...props, type: 'fills' };

  return <Layer<P, 'fills'> {...all} />;
};

/** Lines from GeoJSON (line strings, and polygon outlines), styled per feature (`<Layer type="lines">`) */
export const Lines = <P = Record<string, unknown>>(props: Omit<LayerProps<P, 'lines'>, 'type'>): ReactNode => {
  const all: LayerProps<P, 'lines'> = { ...props, type: 'lines' };

  return <Layer<P, 'lines'> {...all} />;
};
