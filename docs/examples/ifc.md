# IFC models

Two BIM models read from their IFC files by the models layer (`addModels({ url, format: 'ifc' })`: web-ifc in a
worker of its own): the Karlsruhe Institute of Technology's FZK-Haus at the site its file gives, and buildingSMART's
Duplex beside it. Their storeys are shown up to the one chosen (`setStoreys`); an element clicked is highlighted
(`setHighlight`) and gives its IFC attributes and property sets. See [IFC models](../layers/models#ifc-models).

<LiveExample slug="ifc" height="560px" />

<ExampleCalls slug="ifc" />

TypeScript and React only here: in Python and React Native an IFC file is added the same way (`format="ifc"`), as in
[a section box](./section-box).

::: code-group

<<< @/../examples/ifc/main.ts [TypeScript]

<<< @/../examples/react/ifc/main.tsx [React]

<<< @/../examples/element/ifc/index.html [Web component]

<<< @/../examples/element/ifc/main.ts [Web component (script)]

:::

FZK-Haus: Institute for Automation and Applied Informatics (IAI), Karlsruhe Institute of Technology (KIT). Duplex:
buildingSMART community sample files, CC BY 4.0. web-ifc: ThatOpen, MPL-2.0.
