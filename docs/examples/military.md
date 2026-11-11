# A tactical situation

A situation in Champagne, made up for the example:

- **Units** drawn as their military symbols from their codes (`addMilitarySymbols` of `isard/military`, the symbols
  built by milsymbol). The friendly units are in blue: an infantry company, an armoured battalion, an artillery
  battery and a motorized infantry company. The hostile ones are in red.
- **The plan's graphics** from their codes and control points (`tacticalGraphic`, `addTacticalGraphics`): a brigade
  boundary, phase line BLUE, the axes of the main attack on objective EAGLE and of the supporting attack, and a
  planned assembly area (dashed).

The codes come in both forms: MIL-STD-2525C's 15 letters and the 20 digits of 2525D and APP-6D. See
[Military symbols](../layers/military).

<LiveExample slug="military" react height="560px" />

<ExampleCalls slug="military" />

::: code-group

<<< @/../examples/military/main.ts [TypeScript]

<<< @/../examples/react/military/main.tsx [React]

<<< @/../examples/python/military.py [Python]

<<< @/../examples/react-native/military/main.tsx [React Native]

<<< @/../examples/element/military/index.html [Web component]

<<< @/../examples/element/military/main.ts [Web component (script)]

<<< @/../examples/shared/military.ts [Shared]

:::
