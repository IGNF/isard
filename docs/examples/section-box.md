# A section box

buildingSMART's sample building (its architecture, its structure, its ventilation: three IFC files read in the page
by `loadIfc`, each placed by its own georeferencing) cut by a box, `map.setClipBox`. What lies outside the box is cut,
as in a BIM viewer: from under the floor to 1.5 m above it, the plan of the ground floor, its walls cut and their
sections filled; or what lies inside it, a cutaway into the building. The discs on the box's faces size it, the one
under its foot moves it; the map tells each change by the `'clipbox'` event. A slider turns it. See
[a section box](../layers/models#a-section-box).

<LiveExample slug="section-box" react height="560px" />

TypeScript and React only: web-ifc reads the IFC files in the page, which the [notebook widget](../python/) cannot drive from Python.

::: code-group

<<< @/../examples/section-box/main.ts [TypeScript]

<<< @/../examples/react/section-box/main.tsx [React]

:::

buildingSMART International, Certification datasets (Simple-Scene, IFC4), CC BY 4.0. web-ifc: ThatOpen, MPL-2.0.
