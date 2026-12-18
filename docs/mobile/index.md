# The examples on a phone

The examples run on a phone in an app: a home screen, then each example full screen, laid out for a phone (its panel
folded along the bottom, a back button over the map). The app opens in **Expo Go**, a free app (App Store, Google Play)
that runs apps under development: no build of ours to install from a store, and the examples kept up to date. Its
sources are in [`apps/mobile`](https://github.com/IGNF/isard/tree/main/apps/mobile): each example's page in a WebView
(`react-native-webview`), which is also how to put a map in your own app today.

## Ask for access

Expo Go opens the app only for the members of its organization on Expo. To be invited,
[ask for access](https://github.com/IGNF/isard/issues/new?template=mobile-access.yml) with your email: the invitation
comes from Expo once the maintainer has sent it. Accept it (creating your free Expo account then, if you have none).

## Open the app

1. Install Expo Go: [App Store](https://apps.apple.com/app/expo-go/id982107779),
   [Google Play](https://play.google.com/store/apps/details?id=host.exp.exponent).
2. In Expo Go, sign in with your Expo account (the **Profile** tab).
3. Scan the code: with the camera on an iPhone, from Expo Go's home on Android.

<img src="/mobile-qr.svg" alt="The app's QR code" width="220" height="220" style="background: #fff; padding: 8px; border-radius: 8px">

On the phone itself, [this link](exp://u.expo.dev/03b20be1-5137-494a-928e-7257992c50de?channel-name=preview&runtime-version=1.0.0)
opens it. Expo Go keeps it in its recent projects, and it takes the latest examples each time it starts.

## What differs from the browser

The examples are the documentation's, isard loaded from jsDelivr. The services that answer some origins only do not
answer the app's pages: the IGN's Bâtiments 3D (beta) is left out, the style's raised buildings drawn in its place.
