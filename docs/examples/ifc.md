# IFC models

Two BIM models read from their IFC files in the page by `loadIfc` (`isard/formats`: web-ifc in a worker of its own):
the Karlsruhe Institute of Technology's FZK-Haus at the site its file gives, and buildingSMART's Duplex beside it.
Each storey is a model layer, shown up to the one chosen; an element clicked is highlighted (`setHighlight`) and gives its IFC attributes and
property sets. See [IFC models](../layers/models#ifc-models).

<LiveExample slug="ifc" height="560px" />

<ExampleCalls slug="ifc" />

TypeScript and React only here: in Python and React Native the IFC files are read in the page too, their storeys given
to the map as handles, as in [a section box](./section-box).

::: code-group

<<< @/../examples/ifc/main.ts [TypeScript]

<<< @/../examples/react/ifc/main.tsx [React]

<<< @/../examples/element/ifc/index.html [Web component]

<<< @/../examples/element/ifc/main.ts [Web component (script)]

:::

FZK-Haus: Institute for Automation and Applied Informatics (IAI), Karlsruhe Institute of Technology (KIT). Duplex:
buildingSMART community sample files, CC BY 4.0. web-ifc: ThatOpen, MPL-2.0.
