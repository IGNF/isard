# Find a building

What a digital twin application does with an object it lists (a simulation's buildings, a table of pipes): bring it
into view and show it, wherever it is. The tallest buildings around the Opéra are found by their attributes in the BD
TOPO (its WFS: their footprint, their ground's altitude, their height) and listed. A double click on one:

1. frames it from its ground to its roof, all of it in view at the pitch chosen (`map.fitBounds` with a box in space,
   its BD TOPO altitudes raised by the geoid: `map.geoidHeight`);
2. loads the tiles of Bâtiments 3D over it to their finest level, whether the camera is there yet or not
   (`refine`, resolved once they are all there);
3. finds it in them by its BD TOPO id, `cleabs`, also Bâtiments 3D's (`find`), and colors it (`featureColor`).

A pipe underground or a building hidden behind others is framed the same: its box is in space, not on the ground. See
[3D Tiles](../layers/tiles3d#finding-a-feature-in-them).

The data is a beta of the IGN, shown here to test implementations: its server answers isard's documentation and the
IGN's sites only.

<LiveExample slug="find-building" react height="560px" />

::: code-group

<<< @/../examples/find-building/main.ts [TypeScript]

<<< @/../examples/react/find-building/main.tsx [React]

<<< @/../examples/python/find-building.py [Python]

<<< @/../examples/react-native/find-building/main.tsx [React Native]

:::
