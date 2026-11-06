# 3D Tiles

The photomesh of the Métropole Européenne de Lille (2020, 5 cm, open data) streamed as 3D Tiles over the IGN orthophoto. Its server is slow on a cold file: the first tiles may take a few seconds.

The form shows a tileset of any URL in its place (its server must allow this page: CORS), framed once its root is read
(`bounds`, `fitBounds`); `?url=` in the example's address opens it there, a link to share
(`live/tiles3d/?url=https://…/tileset.json` on this site).

<LiveExample slug="tiles3d" react height="520px" />

<ExampleCalls slug="tiles3d" />

::: code-group

<<< @/../examples/tiles3d/main.ts [TypeScript]

<<< @/../examples/react/tiles3d/main.tsx [React]

<<< @/../examples/python/tiles3d.py [Python]

<<< @/../examples/react-native/tiles3d/main.tsx [React Native]

<<< @/../examples/element/tiles3d/index.html [Web component]

<<< @/../examples/element/tiles3d/main.ts [Web component (script)]

:::
