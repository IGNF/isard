# A georeferenced BIM scene

buildingSMART's sample scene, one IFC file per discipline (architecture, structure, HVAC, the garden, the terrain, a
bridge, a road, a railway, plumbing, electrical), each read in the page by `loadIfc` and placed by its own
georeferencing: its `IfcMapConversion` in UTM zone 60 south, taken by `model.place` to a longitude, a latitude, a height
above the sea and a heading (the conversion's rotation and the grid's convergence). Nothing places them by hand, yet
they fit together. Each file shown or hidden; an element clicked highlighted, its IFC properties shown. See
[IFC models](../layers/models#ifc-models).

<LiveExample slug="ifc-scene" react height="560px" />

<ExampleCalls slug="ifc-scene" />

TypeScript and React only here: in Python and React Native the IFC files are read in the page too, their storeys given
to the map as handles, as in [a section box](./section-box).

::: code-group

<<< @/../examples/ifc-scene/main.ts [TypeScript]

<<< @/../examples/react/ifc-scene/main.tsx [React]

<<< @/../examples/element/ifc-scene/index.html [Web component]

<<< @/../examples/element/ifc-scene/main.ts [Web component (script)]

:::

buildingSMART International, Certification datasets (Simple-Scene, IFC4), CC BY 4.0. web-ifc: ThatOpen, MPL-2.0.
