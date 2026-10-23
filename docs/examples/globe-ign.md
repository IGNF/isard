# Globe IGN

The IGN's data on the globe, as iTowns' globe examples show it: the orthophotos over the relief (RGE ALTI), PLAN IGN's
vector tiles drawn over them without their land fills (its roads, water and labels), the BD TOPO buildings in 3D, a
scale, a minimap, the navigation buttons and a search of the Géoplateforme's places (type a place, pick it, the map
flies there).

<LiveExample slug="globe-ign" react height="560px" />

In React, the layers are `<Layer>` components and the scale, minimap, navigation and search `<Control>`.

::: code-group

<<< @/../examples/globe-ign/main.ts [TypeScript]

<<< @/../examples/react/globe-ign/main.tsx [React]

:::
