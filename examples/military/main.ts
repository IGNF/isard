/**
 * A tactical situation (#266, `isard/military`): units drawn as their military symbols from their codes
 * (`addMilitarySymbols`, built by milsymbol, the page's, into the map's icons; decluttered as labels are), and the
 * plan's tactical graphics from their codes and control points (`tacticalGraphic`, `addTacticalGraphics`): a brigade
 * boundary, a phase line, the axes of the main and supporting attacks, an objective, a planned assembly area. The
 * codes in both forms: MIL-STD-2525C's letters and the 20 digits of 2525D and APP-6D. Made up for the example.
 */
import { GeoMap } from 'isard';
import {
  addMilitarySymbols,
  addTacticalGraphics,
  mergeTactical,
  milsymbolProvider,
  tacticalGraphic,
} from 'isard/military';
import ms from 'milsymbol';
import { CAMERA, GRAPHICS, SIZE, UNITS, type Unit } from '../shared/military.ts';
import { element } from '../shared/page.ts';

const map = await GeoMap.create(element('map'), { ...CAMERA, basemap: 'ign-plan', projection: 'mercator' });

// The plan under the units
addTacticalGraphics(map, mergeTactical(GRAPHICS.map((g) => tacticalGraphic(g.sidc, g.points, g.options))));
addMilitarySymbols<Unit>(map, {
  provider: milsymbolProvider(ms),
  data: UNITS,
  sidc: (p) => p.sidc,
  // Its designation beside the frame
  symbol: (p) => ({ uniqueDesignation: p.name }),
  size: SIZE,
});
