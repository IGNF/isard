# React Native

`isard-react-native` puts the map in a React Native app: `<IsardMapView>` holds isard's page in a WebView, the app's
props and ref driving it. The map runs as it does in a browser (WebGPU, which the WebView must give; WebAssembly, its
workers), on iOS and iPadOS 26 and later, and on Android 12 and later with an Android System WebView 121 or later on a
Qualcomm (Adreno) or ARM (Mali) GPU, as Chrome ships WebGPU there; the app speaks to it in messages. Elsewhere
(an older iOS, another Android GPU) the map is not made and `onError` says why (`isard: WebGPU is not available…`).

<PhoneExample slug="react-native/places" />

Above, the app runs on the web through [React Native for Web](https://necolas.github.io/react-native-web/): the same
component holds the same page in an iframe, with the same messages as in the app's WebView, so what runs here runs in
the app. Tap a place, or fly to one.

::: code-group

<<< @/../examples/react-native/places/main.tsx [React Native]

:::

Next: [install it](./installation), [the view](./view) (its props and its ref), [the phone's location](./location),
[what crosses the bridge](./bridge).
