# Military symbols

`isard/military` draws units, equipment and events with the standard military symbols (NATO APP-6, MIL-STD-2525),
and the graphics of a plan: boundaries, phase lines, axes of advance and areas. Both read a symbol's code (SIDC) in
either form:

- **Letters** (MIL-STD-2525B and C, APP-6B): 15 characters, as `SFGPUCI----E---`.
- **Digits** (MIL-STD-2525D and E, APP-6D and E): 20 digits, as `10031000151211000000`.

## Symbols

The symbols are drawn by [milsymbol](https://github.com/spatialillusions/milsymbol) (MIT). isard does not import it:
the application installs it (`npm install milsymbol`) and hands it over. It then comes from the application's bundle,
which also works on a closed network.

```ts
import { addMilitarySymbols } from 'isard/military';
import ms from 'milsymbol';

const units = addMilitarySymbols(map, {
  milsymbol: ms,
  data: units, // Point features
  sidc: (p) => p.sidc,
  // milsymbol's options beside the code: its fields, colors, direction…
  symbol: (p) => ({ uniqueDesignation: p.name, higherFormation: p.formation }),
  size: 30, // milsymbol's size, CSS pixels (the default)
  height: 0, // metres over the ground
});

units.setData(next);
units.remove();
```

- Each code with its options is drawn once into the map's icons, at twice its CSS size (sharp on a dense screen).
- A symbol's anchor (the frame's center, or the foot of a headquarters staff) stands on its point.
- The symbols are decluttered as labels are: one that would overlap another waits until the camera makes room. To show
  them all, set `overlap: true`.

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
| Boundary | `GLB---` | `110100` | the line, its echelon at its middle (the digits' amplifier, or `echelon`) |
| Phase line | `GLP---` | `140300` | the line, `PL name` at both ends |
| Axis of advance, main attack | `OLAGM-` | `151403` | an arrow from the first point to the last, filled |
| Axis of advance, supporting attack | `OLAGS-` | `151404` | the same, outlined |
| Assembly area | `GAA---` | `150200`, `150300` | the area, `AA name` in its middle |
| Objective | `OAO---` | `151700` | the area, `OBJ name` |
| General area, area of operations | `GAG---` | `120100` | the area, its name |

- **Color**: by the identity, friend in blue, hostile in red, neutral in green, unknown in yellow. In letters, the
  second one (`F`, `H`, `N`, `U`…); in digits, the fourth (3 friend, 6 hostile…).
- **Planned**: a graphic planned is dashed. In letters, its status is `A`; in digits, its seventh digit is 1.
- **Axis**: its arrow is `width` metres across at its start (default a tenth of its length), two thirds of it at its
  head.

The graphics are laid out in metres east and north of their first point, which suits a plan's scale (tens of
kilometres). `tacticalKind(sidc)` says whether a code is one drawn here.

See the [example](../examples/military).
