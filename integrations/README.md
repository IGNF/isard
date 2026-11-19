# Integrations

isard inside other applications. Each integration is a thin host around the **viewer** (`apps/viewer`): a standalone
page of isard (its globe, relief, basemaps, layers) that takes its orders through a small message **bridge** and
reports clicks and camera moves back. The host serves the viewer's built folder, sends it messages (a camera, a
basemap, a GeoJSON layer, a tile URL, a point cloud) and listens to its answers; it needs no JavaScript of its own.

| Integration | Host | |
|---|---|---|
| [`qgis/`](qgis/) | QGIS 3.28 and later, QGIS 4 | the **isard 3D view** plugin: the QGIS map and its layers in 3D, synced both ways |

The bridge works over HTTP (Server-Sent Events from the host, `POST` from the viewer) or `postMessage` (the viewer in
an iframe or a web view). Its messages are typed in `apps/viewer/src/protocol.ts` and listed in
[the viewer's guide](../docs/guide/viewer.md#the-protocol), which also shows how to embed the viewer in another tool.
A new integration only has to:

1. serve `apps/viewer/dist` (built by `bun run build`) on `127.0.0.1`, or bundle a copy of it as the QGIS plugin does;
2. open it with `?bridge=1` and answer `GET /bridge/events` and `POST /bridge/message`, or load it in an iframe and
   use `postMessage`;
3. translate the host's state into the bridge's messages, and its messages (clicks, camera) back.

`bun run viewer` runs the reference host (`scripts/dev/viewer.ts`): the same bridge, for local files and for trying
messages with `curl`.
