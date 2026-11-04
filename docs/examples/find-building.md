# Find a building

Type an address: the map shows the building there in 3D, colored.

What happens, step by step:

1. **The address.** The Géoplateforme's completion service suggests addresses as you type
   (`geoplateformeGeocode`) and gives the position of the one chosen.
2. **The building.** The BD TOPO's buildings around that position are asked of the Géoplateforme's WFS, and the
   nearest one is taken: an address's position lies on the facade, by the street, not inside the building. The BD
   TOPO gives its outline, the altitude of its ground and its height.
3. **The camera.** The map frames the building from its ground to its roof (`map.fitBounds` with a box in space). The
   BD TOPO's altitudes are raised by the geoid (`map.geoidHeight`) to match the heights of Bâtiments 3D.
4. **The 3D tiles.** The tiles of Bâtiments 3D over the building are loaded to their finest level, even before the
   camera gets there (`refine`).
5. **The color.** The building is found in those tiles by its BD TOPO identifier, `cleabs` (`find`), and colored
   orange (`featureColor`).

This is what a digital twin application does with an object it is asked for (a building listed by a simulation, a
pipe in a table): bring it into view and show it, wherever it is. A pipe underground or a building hidden behind
others is framed the same way: its box is in space, not on the ground. See
[3D Tiles](../layers/tiles3d#finding-a-feature-in-them).

The data is a beta of the IGN, shown here to test implementations: its server answers isard's documentation and the
IGN's sites only.

<LiveExample slug="find-building" react height="560px" />

<ExampleCalls slug="find-building" />

::: code-group

<<< @/../examples/find-building/main.ts [TypeScript]

<<< @/../examples/react/find-building/main.tsx [React]

<<< @/../examples/python/find-building.py [Python]

<<< @/../examples/react-native/find-building/main.tsx [React Native]

<<< @/../examples/shared/find-building.ts [shared/find-building.ts]

<<< @/../examples/shared/buildings.ts [shared/buildings.ts]

<<< @/../examples/element/find-building/index.html [Web component]

<<< @/../examples/element/find-building/main.ts [Web component (script)]

:::
