# Getting started

## Installation

::: code-group

```sh [npm]
npm install isard react react-dom
```

```sh [bun]
bun add isard react react-dom
```

```sh [yarn]
yarn add isard react react-dom
```

```sh [pnpm]
pnpm add isard react react-dom
```

:::


React 18 or 19. The components are rendered in the browser only (the engine draws through WebGPU, or WebGL2 where a
browser has no WebGPU): with server rendering, load the component that holds the map on the client (`'use client'`,
`next/dynamic` with `ssr: false`).

With Vite, add the package's plugin, which serves the engine and its workers as for the rest of the package (see
[with a bundler](../guide/getting-started#with-a-bundler)):

```ts
// vite.config.ts
import isard from 'isard/vite';
import { defineConfig } from 'vite';

export default defineConfig({ plugins: [isard()] });
```

## Quick start

A map fills its element: give it a size. Its children are the layers and overlays drawn on it.

```tsx
import { IsardMap, Layer, Marker, Popup } from 'isard/react';

export function Map({ routes }: { routes: GeoJSON.FeatureCollection }) {
  return (
    <IsardMap center={[2.3499, 48.8566]} zoom={15} style={{ height: 480 }}>
      <Layer type="lines" data={routes} color="#0057b8" width={3} />
      <Marker lonLat={[2.3499, 48.853]}>
        <Popup offset={[0, -34]}>
          <b>Notre-Dame</b>
        </Popup>
      </Marker>
    </IsardMap>
  );
}
```

Change `routes` and the line layer gets its new data, the layer kept; remove the `<Marker>` and it leaves the map.

## Next steps

- [The map](./map): its props, its events, its ref, a controlled camera.
- [Hooks](./hooks): `useMap` and `useMapEvent` under the map.
- [Layers](./layers): every layer type as a `<Layer>`, how its props update it, their order.
