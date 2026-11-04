# An ortho on the roofs

The IGN's orthophotos draped on the roofs of Bâtiments 3D (the IGN's buildings in 3D Tiles, untextured, a beta) around
the Opéra, the Plan IGN on the ground. The orthophotos are a raster layer off the ground (`ground: false`: its tiles
load as the ground's would, drawn on the buildings only), laid on the buildings by their `drape`: each point of a face
takes the photo's color where it stands, whatever its height. **Roofs** lays it on the faces looking up, **All faces**
on the walls too (the photos stretched down them), **None** takes it away (`setDrape`).

The BD ORTHO is not a true ortho: away from the centre of its photos, the tall buildings lean, and the edges of their
roofs catch some of their walls and the street. A raster made for the roofs (a solar potential, a heat map) has no such
lean. See [3D Tiles](../layers/tiles3d#rasters-draped-on-them).

The data is a beta of the IGN, shown here to test implementations: its server answers isard's documentation and the
IGN's sites only.

<LiveExample slug="ortho-roofs" react height="560px" />

<ExampleCalls slug="ortho-roofs" />

::: code-group

<<< @/../examples/ortho-roofs/main.ts [TypeScript]

<<< @/../examples/react/ortho-roofs/main.tsx [React]

<<< @/../examples/python/ortho-roofs.py [Python]

<<< @/../examples/react-native/ortho-roofs/main.tsx [React Native]

<<< @/../examples/element/ortho-roofs/index.html [Web component]

<<< @/../examples/element/ortho-roofs/main.ts [Web component (script)]

:::
