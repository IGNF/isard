# The phone's location

The device's position comes from the app, not the page: [`expo-location`](https://docs.expo.dev/versions/latest/sdk/location/)
watches it (`npx expo install expo-location`, its permission's text in `app.json`), and the app draws it as layers of
the view, a dot within the circle of its accuracy, their data set again as it moves (`setData` in the page). A button
follows it, the view's ref easing the camera to each new position; a move of the user's own stops the following. The
watch is a small hook of the example's own (`useLocation`): the permission asked, the subscription removed when the
component goes, the app's component writing no effect.

<PhoneExample slug="react-native/location" />

Above, the browser's geolocation answers in place of the phone's (the examples' build puts a few lines over
`navigator.geolocation` in place of `expo-location`, as Expo's web module does); refused, or without one, the IGN's
head office stands in for the position.

::: code-group

<<< @/../examples/react-native/location/main.tsx [React Native]

<<< @/../examples/react-native/shared/location.ts [useLocation]

:::
