# Measure

Lengths in space between points clicked on what the map draws: the roofs of Bâtiments 3D (the IGN's buildings in 3D
Tiles) as the IGN relief, around the Tour Montparnasse. A click picks the point the scene shows there
(`map.pickSurface`: its position and its height above the relief, whatever the layer that drew it); its altitude is
the relief's there (`map.elevationAt`) and that height. The line is a line in space (`addLines` with
`altitudeReference: 'ground'`, each point at its height above the relief), hidden by the buildings in front of it; its
points and each segment's length in space and rise are labelled over the map in SVG, placed again at each frame
(`map.project` at each point's height, on `render`), and the panel gives the whole line's length in space and along
the ground, and its rise.

Click the foot of the tower, then its top: its height. A right drag turns around the point it grabs, the roof as the
ground, which stays under the pointer (`map.setRotateAroundPointer`).

The tool is the application's, built on the map's API: picking, lines in space, projection and the relief's altitudes are
all it needs.

<LiveExample slug="measure" react height="560px" />

::: code-group

<<< @/../examples/measure/main.ts [TypeScript]

<<< @/../examples/react/measure/main.tsx [React]

<<< @/../examples/shared/measure.ts [shared/measure.ts]

:::
