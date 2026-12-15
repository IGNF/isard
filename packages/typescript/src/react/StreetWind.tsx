/** `<StreetWind>`: the wind through a city's streets (`map.addStreetWind`) as a component */

import type { ReactNode } from 'react';
import { Layer, type LayerProps } from './Layer.tsx';

/** The props of `<StreetWind>`: the options of `map.addStreetWind`; `wind` the wind far away, `[u, v]` m/s, the flow
 * turned to it at once as it changes */
export type StreetWindProps = Omit<LayerProps<Record<string, unknown>, 'streetWind'>, 'type'>;

/** The wind through the streets around the view, round the buildings of a basemap's vector tiles
 * (`map.addStreetWind`: its options as props) */
export const StreetWind = (props: StreetWindProps): ReactNode => <Layer type="streetWind" {...props} />;
