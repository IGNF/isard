# Bâtiments 3D by an attribute

The IGN's buildings in 3D (3D Tiles 1.1, a beta) colored by their BD TOPO attributes, a thematic map: by use
(`usage_1`), by height (`hauteur`) or by age (`date_d_apparition`), changed at run time (`setStyle({ featureColor })`).
Each building's color comes from its properties, once a tile (`featureColor`), and is read on the GPU by its feature's
number: a tile is colored in the frame it is first drawn in, never a frame in the layer's color as the tiles refine;
a theme changed recolors the tiles over a few frames, each keeping its old colors meanwhile. See
[3D Tiles: colored by their properties](../layers/tiles3d#colored-by-their-properties).

`bun run feature-colors` keeps it so: the example opened with its layer in magenta, each frame captured while the camera
moves, the theme changes and it stays still, none may show the layer's color (WebGPU and the WebGL2 fallback; on Linux
`--angle=vulkan` for the GPU).

<LiveExample slug="batiments-3d-theme" react height="520px" />

<ExampleCalls slug="batiments-3d-theme" />

::: code-group

<<< @/../examples/batiments-3d-theme/main.ts [TypeScript]

<<< @/../examples/react/batiments-3d-theme/main.tsx [React]

<<< @/../examples/python/batiments-3d-theme.py [Python]

<<< @/../examples/react-native/batiments-3d-theme/main.tsx [React Native]

<<< @/../examples/element/batiments-3d-theme/index.html [Web component]

<<< @/../examples/element/batiments-3d-theme/main.ts [Web component (script)]

<<< @/../examples/shared/batiments-3d-theme.ts [The themes]

:::
