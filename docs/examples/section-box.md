# A section box

The KIT's FZK-Haus, a house of two storeys under a gabled roof (its IFC file read in the page by `loadIfc` and set on
its plot in Karlsruhe by its `IfcSite`'s latitude, longitude and true north), cut by a volume, `map.setClipVolume`: a
box, a cylinder or a prism on a five-sided plot. What lies inside it is cut, all around it stays: from 1.2 m above the
ground floor up, the roof and the attic taken away, the rooms seen from above, its walls, doors and windows cut and
their sections filled; or what lies outside it, as a BIM viewer's section box. The discs on a box's faces, a
cylinder's rim, a polygon's vertices, its top and its bottom size it, the one at its middle moves it; the map tells each
change by the `'clipvolume'` event. Standing inside (`setFirstPerson`), the eye looks all around, up to the sky. **Orthographic** (`setOrthographic`) shows the cut
through parallel rays, as a plan or an elevation. See [a section box](../layers/models#a-section-box).

<LiveExample slug="section-box" height="560px" />

<ExampleCalls slug="section-box" />

In Python and React Native the IFC files are read in the page too (`m.module("isard").load_ifc(url)`), their places
and storeys kept there as handles (`model.get("storeys").at(0).load()`) and given to the map without coming back.

::: code-group

<<< @/../examples/section-box/main.ts [TypeScript]

<<< @/../examples/react/section-box/main.tsx [React]

<<< @/../examples/python/section-box.py [Python]

<<< @/../examples/react-native/section-box/main.tsx [React Native]

<<< @/../examples/element/section-box/index.html [Web component]

<<< @/../examples/element/section-box/main.ts [Web component (script)]

:::

AC20-FZK-Haus: Karlsruhe Institute of Technology (KIT), Institute for Automation and Applied Informatics, from web-ifc's
public test files. web-ifc: ThatOpen, MPL-2.0.
