# 3D Tiles in Draco

A piece of the photomesh of the Métropole Européenne de Lille (2020, 5 cm, Licence Ouverte 2.0) around the Grand Place,
its geometry compressed with Draco (`KHR_draco_mesh_compression`), over the IGN orthophoto: 232 small b3dm tiles
(26.6 MB, 45.4 MB in the source), each decoded by the Draco module in the decoder workers. The tiles are made from the
source by `scripts/dev/draco-tileset.ts` (textures, bounding volumes and geometric errors unchanged) and served from
[isard-data](https://github.com/graffkevin/isard-data/tree/main/tiles3d/lille-draco).

<LiveExample slug="tiles3d-draco" height="520px" />

<ExampleCalls slug="tiles3d-draco" />

::: code-group

<<< @/../examples/tiles3d-draco/main.ts [TypeScript]

<<< @/../examples/react/tiles3d-draco/main.tsx [React]

<<< @/../examples/python/tiles3d-draco.py [Python]

<<< @/../examples/react-native/tiles3d-draco/main.tsx [React Native]

<<< @/../examples/element/tiles3d-draco/index.html [Web component]

<<< @/../examples/element/tiles3d-draco/main.ts [Web component (script)]

:::
