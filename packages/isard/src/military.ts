/**
 * `isard/military` (#266): military symbols and tactical graphics. Points drawn as the standard symbols of their code
 * (APP-6, MIL-STD-2525), built by milsymbol, the application's (`npm install milsymbol`, handed over); the lines and
 * areas of a plan (boundaries, phase lines, axes of advance, areas) from their code and control points.
 *
 *   import ms from 'milsymbol';
 *
 *   import { addMilitarySymbols, addTacticalGraphics, tacticalGraphic } from 'isard/military';
 *
 *   addMilitarySymbols(map, { milsymbol: ms, data: units, sidc: (p) => p.sidc });
 *   addTacticalGraphics(map, tacticalGraphic('10032500211101000000', [[5.6, 45.1], [5.8, 45.3]]));
 */

export {
  addTacticalGraphics,
  type TacticalGraphics,
  type TacticalGraphicsOptions,
  type TacticalHost,
} from './military/graphics.ts';
export {
  addMilitarySymbols,
  type MilitaryHost,
  type MilitarySymbolOptions,
  type MilitarySymbols,
  type Milsymbol,
  type MilsymbolOptions,
} from './military/symbols.ts';
export {
  mergeTactical,
  type TacticalGraphic,
  type TacticalKind,
  type TacticalOptions,
  type TacticalProperties,
  tacticalGraphic,
  tacticalKind,
} from './military/tactical.ts';
