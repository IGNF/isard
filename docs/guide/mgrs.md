# MGRS and UTM

Defence and civil security teams give a position in MGRS (`31U DQ 48252 11954`) or UTM (`31N 448252 5411954`) rather
than in degrees. isard writes and reads both, draws the MGRS grid, shows the pointer's position in either, and its
search box flies to one.

```ts
import { fromMgrs, toMgrs, toUtm } from 'isard';
import { CoordinatesControl, SearchControl } from 'isard/ui';

map.addMgrsGrid(); // zones and bands, then the 100 km squares named, then 10 km and 1 km lines
map.addControl(new CoordinatesControl({ crs: 'MGRS' }), 'bottom-left'); // or 'UTM'; a click copies it
map.addControl(new SearchControl()); // "31U DQ 48252 11954" flies there, as an address does

toMgrs([2.2945, 48.8584]); // '31U DQ 48252 11954', to the metre
toMgrs([2.2945, 48.8584], 3); // '31U DQ 482 119', to 100 m
fromMgrs('31UDQ4811'); // { lonLat: the middle of that kilometre, precision: 1000 }
toUtm([2.2945, 48.8584]); // { zone: 31, hemisphere: 'N', easting: 448252.0, northing: 5411954.9 }
```

- **UTM**: the 6° zone of the position (Norway's 32 V and Svalbard's 31 to 37 X their exceptions), its hemisphere, its
  easting and northing in metres in that zone's transverse Mercator (`EPSG:326zz`, `327zz` south). `toUtm(lonLat, zone)`
  gives a position in another zone's grid; `fromUtm` comes back to longitude and latitude.
- **MGRS**: the zone, the latitude band (C to X, 8° each), the 100 km square's two letters, then 1 to 5 digits each for
  easting and northing within it (10 km to 1 m). `fromMgrs` reads spaces or none, lower case too, and gives the middle
  of the square the text names with its size; it throws on a text that is none.
- Between 80° S and 84° N: the polar caps (UPS) are not written; `toUtm` throws there and the coordinates control shows
  a dash.
- **The grid** draws each zone's lines straight in that zone's projection, cut at its edges, so they bend slightly on the
  map and meet the next zone's at an angle, as on a paper map. Its step follows the zoom (some 120 pixels between lines
  at least, down to 33 for the 100 km squares before the zones alone) and it is made again as the camera stops.
  In Norway and Svalbard the zones are drawn as wide as they are there (32 V over 31 V, no 32 X, 34 X nor 36 X). `color`, `width`, `opacity`, `labels: false`;
  `grid.remove()`.

See the [example](../examples/mgrs).
