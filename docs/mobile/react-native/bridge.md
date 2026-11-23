# What crosses the bridge

The app and the page exchange JSON: the layers are plain data (a color, a width, a ramp of stops). An option read from
each feature's properties is `{ property: 'height', default: 6 }`, made in the page the function of the properties the
TypeScript API takes (a building's height, a circle's color from its own). A layer is sent again only when it changed,
and a change of its data or `values` alone is `setData` and `setValues` in the page. Heavy data sent at every frame
(millions of values a second) is better computed in the page than sent over the bridge.

The map uses the phone's GPU and memory as a page does: a heavy scene (3D Tiles, the whole 3D vector map) may be
closed by iOS on an older phone, in which case the view loads the page again and makes the map again from its props.
