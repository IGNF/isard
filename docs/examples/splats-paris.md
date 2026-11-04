# A square of Paris in splats

A square of Paris (its buildings, its crowd, its buses) captured as 9.98 million Gaussian splats: a SOG file of 137 MB,
cut into 3D Tiles with levels of detail by `bun run splats:tiles` (770 tiles, 248 MB, the coarse levels' splats merged
cell by cell, compressed in SPZ). `addTiles3d` draws the detail the view needs only, under a million splats, sorted
on the GPU and blended off the frame's pass: smooth where the whole file would draw a few frames a second. The scene is
not georeferenced: no basemap under it. The panel counts the splats drawn (`stats().splats`).

Splats: © their authors, CC BY 4.0, served from [isard-data](https://github.com/graffkevin/isard-data). See
[A file of splats](../layers/tiles3d#a-file-of-splats).

<LiveExample slug="splats-paris" react height="560px" />

<ExampleCalls slug="splats-paris" />

::: code-group

<<< @/../examples/splats-paris/main.ts [TypeScript]

<<< @/../examples/react/splats-paris/main.tsx [React]

<<< @/../examples/python/splats-paris.py [Python]

<<< @/../examples/react-native/splats-paris/main.tsx [React Native]

<<< @/../examples/shared/splats-paris.ts [shared/splats-paris.ts]

<<< @/../examples/element/splats-paris/index.html [Web component]

<<< @/../examples/element/splats-paris/main.ts [Web component (script)]

:::
