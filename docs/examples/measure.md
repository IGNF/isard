# Measure

Lengths, areas and heights in space on what the map draws: the roofs of Bâtiments 3D (the IGN's buildings in 3D
Tiles) as the IGN relief, around the Tour Montparnasse. A click picks the point the scene shows there
(`map.pickSurface`: its position and its height above the relief, whatever the layer that drew it); its altitude is
the relief's there (`map.elevationAt`) and that height. By mode, the points make:

- **Distance**: a line, each segment's length in space and rise, the whole line's length in space and along the ground;
- **Area**: a polygon closed on its first point, its area on the ground (as a map shows it) and in space (Newell's: a
  sloping roof's own surface), its perimeter;
- **Height**: each point its line down to the ground under it, and its height.

What is measured is drawn in space (`addLines` with `altitudeReference: 'ground'`, each point at its height above the
relief), hidden by the buildings in front of it, and labelled over the map in SVG, placed again at each frame
(`map.project` at each point's height, on `render`).

Click the foot of the tower, then its top: its height. A right drag turns around the point it grabs, the roof as the
ground, which stays under the pointer (`gestures.rotateAroundPointer`).

The tool is the application's, built on the map's API: picking, lines in space, projection and the relief's altitudes are
all it needs.

<LiveExample slug="measure" react height="560px" />

<ExampleCalls slug="measure" />

::: code-group

<<< @/../examples/measure/main.ts [TypeScript]

<<< @/../examples/react/measure/main.tsx [React]

<<< @/../examples/python/measure.py [Python]

<<< @/../examples/react-native/measure/main.tsx [React Native]

<<< @/../examples/shared/measure.ts [shared/measure.ts]

<<< @/../examples/element/measure/index.html [Web component]

<<< @/../examples/element/measure/main.ts [Web component (script)]

:::
