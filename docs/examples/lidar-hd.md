# LiDAR HD over France

The IGN's LiDAR HD covers the whole of France: some 550 000 tiles of a square kilometre, each a COPC file of ten or
so points a square metre. The map shows it from the whole country down to a roof, finer as you come down:

1. **The whole country, down to zoom 14.** A model of LiDAR HD, shaded: a WMTS of the Géoplateforme, made from the
   same survey (`geoplateformeWmts` with its matrix set `PM_0_18`). The buttons choose it: the surface (MNS, roofs
   and trees), the bare ground (MNT, the points of the ground only) or the heights above it (MNH). Each level's pixels are half the last's:
   some 50 m a pixel at zoom 11.5, 25 m at 12.5, 5 m at 15 (the panel says it). Over it, the survey's footprints as
   cartes.gouv.fr shows them (`LIDAR_HD_FOOTPRINTS`): its blocks, then from zoom 11 its tiles of a square kilometre.
2. **From zoom 14, the points.** `lidarHd()` reads the tiles around the center in the vector tiles of their footprints
   (those cartes.gouv.fr shows, each with its COPC file's URL), each time the camera stops, and opens the nearest
   (36 at most); the others are closed. A file open stays rather than give its place to another hardly nearer (its
   distance counts half): the camera going to and fro does not close and open it again. The files open are traversed as
   one: one point budget, the Géoplateforme's rate of requests (8 a second), the nearest heads first.
3. **Finer still.** In each tile, the octree of its COPC file: its root some metres between points, each level twice
   as fine, down to all of them as the camera comes close.

The places fly there: Notre-Dame de Paris and the Pont du Gard close up, the Viaduc de Millau and the Mer de Glace from afar (some twenty tiles
at once). See [a survey cut in tiles](../layers/pointclouds#a-survey-cut-in-tiles).

<LiveExample slug="lidar-hd" react height="560px" />

<ExampleCalls slug="lidar-hd" />

::: code-group

<<< @/../examples/lidar-hd/main.ts [TypeScript]

<<< @/../examples/react/lidar-hd/main.tsx [React]

<<< @/../examples/python/lidar-hd.py [Python]

<<< @/../examples/react-native/lidar-hd/main.tsx [React Native]

<<< @/../examples/shared/lidar-hd.ts [shared/lidar-hd.ts]

<<< @/../examples/element/lidar-hd/index.html [Web component]

<<< @/../examples/element/lidar-hd/main.ts [Web component (script)]

:::
