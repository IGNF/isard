# A web component

`<isard-map>` in a plain page: its options as attributes, registered by `defineIsardMap()`; once its map is there
(`isard-load`), points added through its API, the camera told as it stops (`isard-moveend`), a point placed where the
map is clicked (`isard-click`). The same element in Angular or Vue: see [A web component](../guide/web-component).

<LiveExample slug="web-component" height="520px" />

::: code-group

<<< @/../examples/web-component/index.html [index.html]

<<< @/../examples/web-component/main.ts [TypeScript]

:::
