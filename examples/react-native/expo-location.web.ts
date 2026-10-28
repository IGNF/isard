/**
 * `expo-location` as the web examples take it: the few of its functions they call, over the browser's
 * `navigator.geolocation` (as Expo's own web module does). The examples' build puts it in place of the package; in an
 * app, the package's native module answers.
 */
import type { LocationObject, LocationOptions, LocationSubscription, PermissionResponse } from 'expo-location';

export enum Accuracy {
  Lowest = 1,
  Low = 2,
  Balanced = 3,
  High = 4,
  Highest = 5,
  BestForNavigation = 6,
}

const geolocation = (): Geolocation | undefined =>
  typeof navigator !== 'undefined' && 'geolocation' in navigator ? navigator.geolocation : undefined;

const permission = (granted: boolean): PermissionResponse =>
  ({ granted, status: granted ? 'granted' : 'denied', canAskAgain: !granted, expires: 'never' }) as PermissionResponse;

/** Granted once a first position comes (the browser asks then), refused otherwise */
export const requestForegroundPermissionsAsync = (): Promise<PermissionResponse> =>
  new Promise((resolve) => {
    const at = geolocation();

    if (!at) {
      resolve(permission(false));

      return;
    }
    at.getCurrentPosition(
      () => resolve(permission(true)),
      () => resolve(permission(false)),
      { timeout: 10_000 },
    );
  });

const locationOf = ({ coords, timestamp }: GeolocationPosition): LocationObject => ({
  timestamp,
  coords: {
    latitude: coords.latitude,
    longitude: coords.longitude,
    altitude: coords.altitude,
    accuracy: coords.accuracy,
    altitudeAccuracy: coords.altitudeAccuracy,
    heading: coords.heading,
    speed: coords.speed,
  },
});

/** Each new position given to `callback`, until `remove` */
export const watchPositionAsync = async (
  options: LocationOptions,
  callback: (location: LocationObject) => void,
): Promise<LocationSubscription> => {
  const at = geolocation();
  const id = at?.watchPosition(
    (position) => callback(locationOf(position)),
    () => undefined,
    { enableHighAccuracy: (options.accuracy ?? Accuracy.Balanced) >= Accuracy.High },
  );

  return { remove: () => (id === undefined ? undefined : at?.clearWatch(id)) };
};
