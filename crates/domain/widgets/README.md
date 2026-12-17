# isard-widgets

> **The logic of the map's widgets, without drawing them.** What a widget shows, computed once for the SDK's DOM, the
> native application and the generated packages, which draw it and read the gestures on it. Pure Rust: no GPU, no
> browser.

```sh
cargo test -p isard-widgets      # the unit tests
```

| Module | |
|---|---|
| `scale` | the scale bar: the round length that fits in its width where a pixel covers some metres (`ScaleBar`), its text (`length_label`) |

The round length itself (1, 2 or 5 times a power of ten) is the view's, `isard_map::camera::scale`, which the
coordinate grids of `isard-layers` read too: neither `isard-map` nor `isard-layers` imports this crate
([the target architecture](../../../docs/contribute/target.md), "Widgets").

Who uses it: the SDK's controls through the map module (`bindings/map`, `isard_map_bg.wasm`, compiled with the first
map), whose declarations generate `scaleBar`, `roundLength` and `lengthLabel` (`map/module.api.ts`). The other widgets
(coordinates, attribution, minimap, overlays, search) come with the next steps of the widgets' slice.
