/**
 * A tactical situation (#266, `isard/military`): units drawn as their military symbols from their codes
 * (`addMilitarySymbols`, milsymbol the page's) and the plan's tactical graphics from their codes and control points
 * (`addTacticalGraphics`). Made up for the example.
 *
 * As a web component: `<isard-map>` in the page (index.html), its options as attributes, the map awaited from it
 * (`ready`).
 */
import { defineIsardMap } from 'isard/element';
import {
  addMilitarySymbols,
  addTacticalGraphics,
  mergeTactical,
  milsymbolProvider,
  tacticalGraphic,
} from 'isard/military';
import ms from 'milsymbol';
import { GRAPHICS, SIZE, UNITS, type Unit } from '../../shared/military.ts';
import { mapElement } from '../../shared/page.ts';

defineIsardMap();

const map = await mapElement().ready;

addTacticalGraphics(map, mergeTactical(GRAPHICS.map((g) => tacticalGraphic(g.sidc, g.points, g.options))));
addMilitarySymbols<Unit>(map, {
  provider: milsymbolProvider(ms),
  data: UNITS,
  sidc: (p) => p.sidc,
  symbol: (p) => ({ uniqueDesignation: p.name }),
  size: SIZE,
});
