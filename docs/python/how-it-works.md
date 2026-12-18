# How it works

The widget is an [anywidget](https://anywidget.dev): a few kilobytes of JavaScript that make the map in the notebook's
page and drive it by messages. isard itself is loaded from jsDelivr, at the version the package was made for, so the
notebook needs the network; its workers start from there too.

- The map's options and its layers are the widget's traits: the layers are sent as JSON when they change, and a change
  of a layer's data alone is set in place (`setData`).
- The calls (`fly_to`, `ease_to`, `set_camera`) are messages to the page; the camera where the map stops comes back as
  a trait, a click as a message.
- The map draws with the browser's GPU, as on a page: the notebook's kernel only sends data. Heavy data (millions of
  points) is better left to a layer that reads it itself (`tiles3d`, `pointcloud`, vector tiles) than sent as GeoJSON.

The package's sources are in [`packages/python`](https://github.com/IGNF/isard/tree/main/packages/python): the
widget's script is made from `js/widget.ts` by `bun packages/python/scripts/build-widget.ts`.
