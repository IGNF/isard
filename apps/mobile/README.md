# isard on a phone

An Expo app to try isard's examples on a phone: a home screen, then each example full screen as the documentation
shows it, laid out for a phone (its panel folded along the bottom, the app's back button over the map). Made to show
isard to colleagues: they open it in Expo Go, nothing to install from a store.

## How it holds the examples

`bun run examples` bundles each example of `examples/` (its `main.ts` with the shared modules, isard left out) with
its page's markup and styles into `src/generated/`, and copies the few data files examples read next to them (the
wind's GRIB2 files, the mall's GeoJSON, a model) into `assets/files/`. The app shows an example in a WebView: its page
imports isard from jsDelivr (the version of `packages/typescript`, published), its workers started from there
through a small script (`packages/python/js/worker-shim.ts`, the notebook widget's), and asks the app for its data files by name. The examples'
pictures (`assets/thumbs/`) are made by `bun run thumbnails` (Chrome draws each page at a phone's width) and kept in
the repository.

A link ending in `/example/<slug>` opens an example (`exp://…/--/example/vector-3d`).

## Run it

```sh
bun install                 # at the repository's root
cd apps/mobile
bun run ios                 # the iOS simulator, in Expo Go (or `bun run start` and scan the QR code with a phone)
```

## Share it with Expo Go

Once (an Expo account, free): `bunx eas-cli login`, then `bunx eas-cli init` (the project on expo.dev, its id in
`app.json`). Then each time:

```sh
bun run examples && bunx eas-cli update --branch preview --environment preview --message "isard 1.11"
```

Colleagues follow the documentation's [The examples on a phone](../../docs/mobile/index.md): Expo Go opens a project's updates for
the members of its organization only (`app.json`'s `owner`), and they ask to be invited with the issue form *Access to
the mobile app*: assigned to the maintainer, who invites the email given (the organization's *Members* page: Expo asks
for its admin's password to invite, which no access token can do). Then Expo Go, the QR code of the `preview` channel.
That code names the runtime version (`app.json`'s `version`): when it changes, make the code again
(`docs/public/mobile-qr.svg`, `bunx qrcode -t svg -o docs/public/mobile-qr.svg "<the link>"`).

Services that answer some origins only do not answer the app's pages: the IGN's Bâtiments 3D (beta) is left out, the
style's raised buildings drawn in its place.
