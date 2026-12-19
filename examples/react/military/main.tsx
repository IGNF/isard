/**
 * A tactical situation in React (#266, `isard/military`): units drawn as their military symbols from their codes
 * (`addMilitarySymbols`, milsymbol the page's) and the plan's tactical graphics from their codes and control points
 * (`addTacticalGraphics`), added to the map once it is there (`useMap`) and taken off with the component. The codes in
 * both forms: MIL-STD-2525C's letters and the 20 digits of 2525D and APP-6D. Made up for the example.
 */
import {
  addMilitarySymbols,
  addTacticalGraphics,
  mergeTactical,
  milsymbolProvider,
  tacticalGraphic,
} from 'isard/military';
import { IsardMap, useMap } from 'isard/react';
import ms from 'milsymbol';
import { useEffect } from 'react';
import { createRoot } from 'react-dom/client';
import { CAMERA, GRAPHICS, SIZE, UNITS, type Unit } from '../../shared/military.ts';
import { element } from '../../shared/page.ts';

const PLAN = mergeTactical(GRAPHICS.map((g) => tacticalGraphic(g.sidc, g.points, g.options)));

/** The plan and the units on the map around while mounted */
const Situation = () => {
  const map = useMap();

  useEffect(() => {
    if (!map) return undefined;

    const plan = addTacticalGraphics(map, PLAN);
    const units = addMilitarySymbols<Unit>(map, {
      provider: milsymbolProvider(ms),
      data: UNITS,
      sidc: (p) => p.sidc,
      symbol: (p) => ({ uniqueDesignation: p.name }),
      size: SIZE,
    });

    return () => {
      units.remove();
      plan.remove();
    };
  }, [map]);

  return null;
};

const App = () => (
  <>
    <IsardMap id="map" {...CAMERA} basemap="ign-plan" projection="mercator">
      <Situation />
    </IsardMap>
    <div className="panel">
      <h1>A tactical situation</h1>
      <p>
        Units as their military symbols (APP-6, MIL-STD-2525), friendly in blue and hostile in red, and the plan's
        graphics: a brigade boundary, phase line BLUE, the main attack on objective EAGLE and the supporting attack, a
        planned assembly area. Made up for the example.
      </p>
    </div>
  </>
);

createRoot(element('root')).render(<App />);
