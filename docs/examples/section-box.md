# A section box

buildingSMART's sample building (its architecture, its structure, its ventilation: three IFC files read in the page
by `loadIfc`, each placed by its own georeferencing) cut by a box, `map.setClipBox`. What lies inside the box is cut,
all around it stays: from 1.5 m above the floor up, the roof and the top of the walls taken away, the plan of the
ground floor seen from above, its walls cut and their sections filled; or what lies outside it, as a BIM viewer's
section box. The discs on the box's faces size it, the one
at its middle moves it; the map tells each change by the `'clipbox'` event. A slider turns it. See
[a section box](../layers/models#a-section-box).

<LiveExample slug="section-box" react height="560px" />

TypeScript and React only: web-ifc reads the IFC files in the page, which the [notebook widget](../python/) cannot drive from Python.

::: code-group

<<< @/../examples/section-box/main.ts [TypeScript]

<<< @/../examples/react/section-box/main.tsx [React]

:::

buildingSMART International, Certification datasets (Simple-Scene, IFC4), CC BY 4.0. web-ifc: ThatOpen, MPL-2.0.
