# Lines of sight

From the Aiguille du Midi's terrace (3842 m), whether the valley of Chamonix, Le Brévent, the summit of the Mont Blanc
and Courmayeur past the massif are seen, over the IGN relief (RGE ALTI) composed over the worldwide Terrain Tiles
(Italy beyond the massif) and the IGN's orthophotos over Sentinel-2: each point named, each line drawn green up to the
first surface in the way and red past it (`map.addLineOfSight`), what it measured listed (`measure()`: seen or not,
the obstacle's distance) and the relief under the line picked drawn (the result's `profile`: the ground, the line,
the obstacle). A click adds a line to where it falls.

The engine draws the solid scene's depth from the first point looking at the second through a narrow view (0.2°
across, its middle pixel some ten centimetres wide at 5 km): the relief, the 3D Tiles, the extrusions and the models;
the depth at its middle is that of the first surface along the line, read back a frame or two later. Each end stands
at its height over the surface drawn under it (the relief as drawn, a roof, a mesh: measured as `surfaceAt` measures
it), so that an end on a sharp summit is not taken inside the finer relief drawn there. The second point is seen when
nothing stands in the way short of it by more than a metre and three thousandths of the line (the relief's and the
depth's precision: a summit the line grazes up to). The relief along a line drawn is loaded for it, as round a
viewshed's observers, wherever the camera looks (Courmayeur, past the massif, off screen); the extrusions, 3D Tiles and
models stand in the way as the map loaded them for its view. `measure()` answers once the map has loaded what it was
loading: the answer the line keeps.

`map.lineOfSight({ from, to })` measures without drawing; its result has the ends' altitudes and the relief's profile
under the line (64 points: distance, ground, line), for a chart.

<LiveExample slug="line-of-sight" react height="560px" />

<ExampleCalls slug="line-of-sight" />

::: code-group

<<< @/../examples/line-of-sight/main.ts [TypeScript]

<<< @/../examples/react/line-of-sight/main.tsx [React]

<<< @/../examples/python/line-of-sight.py [Python]

<<< @/../examples/react-native/line-of-sight/main.tsx [React Native]

<<< @/../examples/element/line-of-sight/index.html [Web component]

<<< @/../examples/element/line-of-sight/main.ts [Web component (script)]

<<< @/../examples/shared/line-of-sight.ts [The points]

:::
