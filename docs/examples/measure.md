# Measure

Lengths in space between points clicked on what the map draws: the roofs of Bâtiments 3D (the IGN's buildings in 3D
Tiles) as the IGN relief, around the Tour Montparnasse. A click picks the point the scene shows there
(`map.pickSurface`: its position and its height above the relief, whatever the layer that drew it); its altitude is
the relief's there (`map.elevationAt`) and that height. The line is drawn over the map in SVG and placed again at each
frame (`map.project` at each point's height, on `render`); each segment is labelled with its length in space and its
rise, and the panel gives the whole line's length in space and along the ground, and its rise.

Click the foot of the tower, then its top: its height. A right drag turns around the point it grabs, the roof as the
ground, which stays under the pointer (`map.setRotateAroundPointer`).

The tool is the application's, built on the map's API: picking, projection and the relief's altitudes are all it needs.
Drawn over the map, the line is not hidden by the buildings in front of it.

<LiveExample slug="measure" height="560px" />

::: code-group

<<< @/../examples/measure/main.ts [TypeScript]

<<< @/../examples/shared/measure.ts [shared/measure.ts]

:::
