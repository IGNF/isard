# isard-data

> **The data the engine draws, with their style, without knowing where they come from.** No MapLibre style, no tile
> format: the domain crates fill them, the engine draws them. Pure Rust: no GPU, no browser, no I/O.

```sh
cargo test -p isard-data
```

| Module | |
|---|---|
| `style` | the style of each feature as the engine draws it, a struct of named values per primitive (fill, line, circle, extrusion) at the four zooms of its tile: `isard-layers::maplibre_style` writes them, `isard-graphic-engine::renderer` packs them into texels; a tile's styles cross from the vector tiles module to the engine as floats (`TileStyles::to_floats`), the only place where a value has an offset |
| `style::layer` | how a vector layer draws a style layer at every zoom: `LayerRule` (what it draws, its zoom range, visibility, the values that follow the zoom), `ZoomCurve` (a value as stops, linear between them) and `LayerAtZoom` (the rule evaluated at the frame's zoom, so that a value moves with the camera and not by steps) |

| `features` | `PropertyValue`, the value of a feature's property whatever its format (read today from 3D Tiles' metadata: `isard-layers::city::tiles3d::metadata`) |

The rest of `features` (the features in isard's columns and their exchange formats) and the other modules (`grids`; the
rest of `style`: its rules and `Binding`) come here as they are ported: see
[the target architecture](../../../docs/contribute/target.md).
