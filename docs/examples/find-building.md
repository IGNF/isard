# Find a building

What a digital twin application does with an object it is asked for: bring it into view and show it, wherever it is.
An address typed (the Géoplateforme's completion, `geoplateformeGeocode`), the building there is found in the BD TOPO
(its WFS around the address's point, which stands on the facade: the nearest building's footprint, its ground's
altitude, its height). Then:

1. it is framed from its ground to its roof, all of it in view at the pitch chosen (`map.fitBounds` with a box in
   space, its BD TOPO altitudes raised by the geoid: `map.geoidHeight`);
2. the tiles of Bâtiments 3D over it are loaded to their finest level, whether the camera is there yet or not
   (`refine`, resolved once they are all there);
3. it is found in them by its BD TOPO id, `cleabs`, also Bâtiments 3D's (`find`), and colored (`featureColor`).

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

<<< @/../examples/shared/find-building.ts [shared/find-building.ts]

<<< @/../examples/shared/buildings.ts [shared/buildings.ts]

:::
