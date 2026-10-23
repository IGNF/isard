---
layout: home

hero:
  name: Isard
  text: Maps that recolor at every mouse move
  tagline: A WebGL2 map engine for large, interactive data layers, labels and 3D Tiles. Rust core in WebAssembly, a small TypeScript API.
  actions:
    - theme: brand
      text: Get started
      link: /guide/getting-started
    - theme: alt
      text: Examples
      link: /examples/
    - theme: alt
      text: API
      link: /api

features:
  - icon: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M13 2 3 14h9l-1 8 10-12h-9l1-8z"/></svg>'
    title: Millions of features, every frame
    details: A whole street network recolored from one tiny texture upload, drawn in the very frame of the mouse move.
    link: /examples/network
    linkText: Travel times on hover
  - icon: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="12" r="10"/><path d="M2 12h20"/><path d="M12 2a15 15 0 0 1 4 10 15 15 0 0 1-4 10 15 15 0 0 1-4-10 15 15 0 0 1 4-10z"/></svg>'
    title: Any basemap, worldwide
    details: OpenFreeMap by default, no key. Any MapLibre style, as images or as sharp geometry, its labels crisp over your data, on a globe that flattens into Web Mercator. IGN data for France.
    link: /guide/basemaps
    linkText: Basemaps and relief
  - icon: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m8 3 4 8 5-5 5 15H2L8 3z"/></svg>'
    title: Everything on the relief
    details: Lines, labels, buildings and fills sit exactly on hills and valleys, at any pitch. Your own GLSL drapes over the ground.
    link: /examples/relief
    linkText: Relief and a ground shader
  - icon: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M6 22V4a2 2 0 0 1 2-2h8a2 2 0 0 1 2 2v18Z"/><path d="M6 12H4a2 2 0 0 0-2 2v6a2 2 0 0 0 2 2h2"/><path d="M18 9h2a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-2"/><path d="M10 6h4M10 10h4M10 14h4M10 18h4"/></svg>'
    title: 3D Tiles, glTF, three.js
    details: Photomeshes and city models, buildings raised to their height, instanced glTF models, all picked by feature. Or your own three.js scene sharing the map's depth.
    link: /examples/tiles3d
    linkText: 3D Tiles
  - icon: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M3 21h18"/><path d="M5 21V10l4-2v13"/><path d="M9 21V5l6-2v18"/><path d="M15 21v-8l4 2v6"/><path d="M12 8h.01M12 12h.01M12 16h.01"/></svg>'
    title: A 3D city as vectors
    details: Streets, buildings and trees drawn as geometry from the tiles, the sun's shadows at any hour, lit windows at night, a shopping mall floor by floor.
    link: /examples/vector-3d
    linkText: A 3D vector map
  - icon: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="4" y="4" width="16" height="16" rx="2"/><rect x="9" y="9" width="6" height="6"/><path d="M9 2v2M15 2v2M9 20v2M15 20v2M2 9h2M2 15h2M20 9h2M20 15h2"/></svg>'
    title: Small, exact, typed
    details: A Rust core in WebAssembly, centimetres at any zoom, frames only on demand, strict TypeScript types end to end.
    link: /architecture
    linkText: Architecture
---

<div class="vp-doc" style="max-width: 860px; margin: 48px auto 0; padding: 0 24px">

## Four lines

```ts
import { GeoMap } from 'isard';

const map = await GeoMap.create(container, { center: [2.4246, 48.8457], zoom: 14 });
const network = map.addNetwork({ nodes, edges, max: 1800 }); // lon/lat pairs, node index pairs
map.on('hover', ({ lonLat }) => lonLat && network.setValues(travelTimes(lonLat))); // one value per node
```

The map fills its container, follows its size, handles mouse and touch, loads the basemap. The values computed in a
`hover` listener are drawn by the very frame of the move. The globe at the top: click anywhere to fly there, or take the arrows to the Moon and Mars.

</div>
