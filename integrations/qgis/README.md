# isard 3D view (QGIS plugin)

The QGIS map and its layers in isard's viewer: the globe, the relief, buildings, point clouds, synced both ways with
the map canvas. For users, see [the plugin's guide](../../docs/guide/qgis.md): install, what is synced, limits. This
page is for working on it.

## Layout

```
isard_viewer/
  __init__.py   QGIS's entry point (classFactory); imports the plugin lazily
  plugin.py     the toolbar button and menu entry, the local server's lifetime, the sync with QGIS (canvas, project)
  dock.py       the dock: the viewer in a Qt WebEngine view, or a control panel opening the browser (no Qt WebEngine,
                or no WebGPU in it)
  webgpu.py     WebGPU in the web view, without QGIS: the Chromium flag asking for it, the viewer's error without it
  layers.py     QGIS layers to bridge messages: vector layers to styled GeoJSON, raster connections to tile URLs, COPC
  convert.py    what is derived without QGIS: provider URIs to tile URLs, colors, bounds
  server.py     the local server (127.0.0.1, a free port): the viewer's files, the bridge, local files, MBTiles
  metadata.txt  the plugin's metadata (its version set by the packaging)
  viewer/       the viewer's build, copied in by the packaging (not committed)
tests/          unit tests of server.py, convert.py and webgpu.py
dist/           the packaged archives (not committed)
```

`server.py`, `convert.py` and `webgpu.py` import nothing from QGIS: they are tested with the standard library alone. Everything
touching QGIS goes through `qgis.PyQt` and `qgis.core`, so the plugin runs on Qt 5 (QGIS 3) and Qt 6 (QGIS 4).

## How it works

The plugin starts `server.py` in a daemon thread. The server serves the viewer and the bridge (`/bridge/events`,
Server-Sent Events to the viewer; `/bridge/message`, the viewer's messages), local files the viewer reads (COPC,
PMTiles) and MBTiles as tiles. `plugin.py` listens to the canvas and the project and sends the camera, the basemap,
the relief and the layers as bridge messages (built by `layers.py`); the viewer's clicks come back as messages and
select the features in QGIS. See [the bridge](../README.md) and [the viewer's protocol](../../docs/guide/viewer.md#the-protocol).

## Develop

```sh
bun run test:qgis     # python3 -m unittest: the server, the conversions, the WebGPU flag, no QGIS needed
bun run qgis:package  # builds the viewer if needed, copies it in, sets the version, writes dist/isard_viewer-<version>.zip
```

To try it from a checkout, link `isard_viewer` into the QGIS profile's `python/plugins` folder: without a bundled
`viewer/`, the plugin serves `apps/viewer/dist` (build it with `bun run build`). Python is checked by Ruff
(`ruff.toml`). `ISARD_QGIS_BROWSER=1` in QGIS's environment forces the browser instead of the panel.
