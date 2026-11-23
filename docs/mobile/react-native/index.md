# React Native

`isard-react-native` puts the map in a React Native app: `<IsardMapView>` holds isard's page in a WebView, the app's
props and ref driving it. The map runs as it does in a browser (WebGPU, or WebGL2 where the WebView has no WebGPU;
WebAssembly, its workers), on iOS 15 and later and on recent Android; the app speaks to it in messages.

<PhoneExample slug="react-native/places" />

Above, the app runs on the web through [React Native for Web](https://necolas.github.io/react-native-web/): the same
component holds the same page in an iframe, with the same messages as in the app's WebView, so what runs here runs in
the app. Tap a place, or fly to one.

::: code-group

<<< @/../examples/react-native/places/main.tsx [React Native]

:::

Next: [install it](./installation), [the view](./view) (its props and its ref), [the phone's location](./location),
[what crosses the bridge](./bridge).
