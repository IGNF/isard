/**
 * The device's position for React Native's examples: `expo-location` asked once for the permission, then watched while
 * the component shows, the subscription removed when it goes. An app's own hook; the map's view needs none of it.
 */
import * as Location from 'expo-location';
import { useEffect, useRef } from 'react';

/** Each new position of the device given to `onLocation` (its latest, a render's state in its scope), as `options` say
 * (read once); nothing without the permission */
export const useLocation = (
  options: Location.LocationOptions,
  onLocation: (location: Location.LocationObject) => void,
): void => {
  const latest = useRef(onLocation);
  const settings = useRef(options);

  latest.current = onLocation;

  // A subscription of the device's, from the first render to the last: the permission may come after the component
  // has gone, the watch removed as soon as it starts then
  useEffect(() => {
    const watch: { subscription?: Location.LocationSubscription; gone: boolean } = { gone: false };

    Location.requestForegroundPermissionsAsync()
      .then(async ({ granted }) => {
        if (!granted || watch.gone) return;
        watch.subscription = await Location.watchPositionAsync(settings.current, (location) =>
          latest.current(location),
        );
        if (watch.gone) watch.subscription.remove();
      })
      .catch(() => undefined);

    return () => {
      watch.gone = true;
      watch.subscription?.remove();
    };
  }, []);
};
