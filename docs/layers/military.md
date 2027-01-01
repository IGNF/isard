# Military symbols

`isard/military` draws units, equipment and events with the standard military symbols (NATO APP-6, MIL-STD-2525),
and the graphics of a plan: boundaries, phase lines, axes of advance and areas. Both read a symbol's code (SIDC) in
either form:

- **Letters** (MIL-STD-2525B and C, APP-6B): 15 characters, as `SFGPUCI----E---`.
- **Digits** (MIL-STD-2525D and E, APP-6D and E): 20 digits, as `10031000151211000000`; 10 more may
  follow (30 in all), which change nothing in a tactical graphic.

## Symbols

In a page, isard draws no symbol itself: a layer asks the application's **provider** for the image of each symbol it shows, once,
and keeps it among the map's images (as MapLibre asks for a style's missing image, `styleimagemissing`). The contract
is one function, `MilitarySymbolProvider`:

```ts
(sidc: string, size: number, fields: Record<string, unknown>) =>
  { width: number; height: number; anchorX: number; anchorY: number; rgba: Uint8Array | Uint8ClampedArray } | undefined;
```

`size` is in the image's pixels across the symbol's frame (twice the layer's CSS size: sharp on a dense screen), the
anchor the image's pixel that stands on the point, `undefined` a code the provider does not draw: that symbol is
absent, and not asked again.

On the web the provider is [milsymbol](https://github.com/spatialillusions/milsymbol) (MIT), through
`milsymbolProvider`. isard does not import it: the application installs it (`npm install milsymbol`) and hands it
over. It then comes from the application's bundle, which also works on a closed network.

```ts
import { addMilitarySymbols, milsymbolProvider } from 'isard/military';
import ms from 'milsymbol';

const units = addMilitarySymbols(map, {
  provider: milsymbolProvider(ms),
  data: units, // Point features
  sidc: (p) => p.sidc,
  // The symbol's fields beside its code, the provider's: milsymbol's options (its fields, colors, direction…)
  symbol: (p) => ({ uniqueDesignation: p.name, higherFormation: p.formation }),
  size: 30, // CSS pixels across the frame (the default)
  height: 0, // metres over the ground
});

units.setData(next);
units.remove();
```

- Each code with its fields is asked once and kept among the map's images, at twice its CSS size, as long as a point has
  it. A field that changes with each `setData` (a speed, a time) has its symbol drawn again each time.
- A symbol's anchor (the frame's center, or the foot of a headquarters staff) stands on its point.
- The symbols are decluttered as labels are: one that would overlap another waits until the camera makes room. To show
  them all, set `overlap: true`.

Natively the contract is the same, a trait: `isard_layers::defense::symbol_images::SymbolImageProvider` (a SIDC, a
size and the fields in, `SymbolImage` out), given by the application; `SymbolImages::resolve` asks it for a layer's
missing images and gives each point's icon; `forget_unused` names those to remove from the map. Without a provider nothing is asked and nothing is reported: the symbols
are simply absent. isard's own symbols are such a provider (`isard_layers::defense::symbols::DrawnSymbols`, feature
`military-symbols`: the symbol from its code, its fields written around it as milsymbol writes them). The native application (`apps/native`)
gives it, and draws the symbols of `--military` with it.

## Tactical graphics

`tacticalGraphic(sidc, points, options)` turns a graphic's code and control points (longitude, latitude) into GeoJSON:
its lines, its filled areas and its labels. `addTacticalGraphics` draws them with the map's feature layers.

```ts
import { addTacticalGraphics, mergeTactical, tacticalGraphic } from 'isard/military';

const plan = mergeTactical([
  tacticalGraphic('10032500181101000000', boundary), // a brigade boundary: X at its middle
  tacticalGraphic('GFGPGLP----KUSX', phaseLine, { name: 'BLUE' }), // PL BLUE at both ends
  tacticalGraphic('10032500001514030000', axis, { name: 'GOLD', width: 2500 }), // the main attack
]);

addTacticalGraphics(map, plan, { width: 2.5 }); // and fillOpacity (0.35), textSize (13); setData(next), remove()
```

| Graphic | Letters (function) | Digits (symbol set 25, entity) | Drawn |
|---|---|---|---|
| Boundary | `GLB---` | `110100` (not its subtypes, `110101` to `110103`) | the line, its echelon at its middle (the digits' amplifier, or `echelon`) |
| Phase line | `GLP---` | `140300` | the line, `PL name` at both ends |
| Axis of advance, main attack | `OLAGM-` | `151403` | an arrow from the first point to the last, filled |
| Axis of advance, supporting attack | `OLAGS-` | `151404` | the same, outlined |
| Assembly area | `GAA---` | `150200`, `150300` | the area, `AA name` in its middle |
| Objective | `OAO---` | `151700` | the area, `OBJ name` |
| General area, area of operations | `GAG---`, `SAO---` | `120100` | the area, its name |

- **Color**: by the identity, friend in blue, hostile in red, neutral in green, unknown in yellow. In letters, the
  second one (`F`, `H`, `N`, `U`…); in digits, the fourth (3 friend, 6 hostile…).
- **Planned**: a graphic planned is dashed. In letters, its status is `A`; in digits, its seventh digit is 1.
- **Axis**: its arrow is `width` metres across at its start (default a tenth of its length), two thirds of it at its
  head.

The graphics are laid out in metres east and north of their first point, which suits a plan's scale (tens of
kilometres). `tacticalKind(sidc)` says whether a code is one drawn here: the
entities of the table exactly, not their other subtypes (a boundary's lateral, forward and rear ones, `110101` to `110103`).

See the [example](../examples/military).
