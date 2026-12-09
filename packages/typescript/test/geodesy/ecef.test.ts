/** An earth-centred, earth-fixed position's longitude and latitude, through the geodesy module (`bindings/geodesy`) */
import { expect, test } from 'bun:test';
import { ecefToLonLat } from '../../src/geodesy/geodesy.api.ts';

test('ECEF to longitude and latitude on WGS 84: the Panthéon', () => {
  // 2.3463° E, 48.8462° N, 60 m above the ellipsoid
  const [lon, lat] = ecefToLonLat(4201842.2, 172164.5, 4779365.5);

  expect(lon).toBeCloseTo(2.3463, 3);
  expect(lat).toBeCloseTo(48.8462, 3);
});
