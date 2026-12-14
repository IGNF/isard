# isard-lidar

> **What is left of the point clouds' legacy crate, until slice 21.5 moves the layer to `isard-layers::lidar`: the
> style the page sets** (`stream::Style`, its numbers read). The formats (LAS, LAZ, COPC, EPT, Potree, a node's
> vertices, the file's CRS, the files of a cloud cut in tiles, the default classes and ramp) and the cloud's tree
> (`source`) are read in `isard-layers::lidar`; which nodes are drawn and loaded is `isard-graphic-engine::streaming`'s;
> the workers' modules are built by `bindings/points` and `bindings/potree`.

```sh
cargo test -p isard-lidar     # the style's numbers read
```

## What is where

| Module | |
|---|---|
| `stream` | the style the page sets on a point cloud (`setPointCloudStyle`), as the engines' point cloud layers read it |

## Its place, and why

- **Frozen**: fixes only, deleted by slice 21 ([the target architecture](../../../docs/contribute/target.md)).
- **What it uses.** Nothing; new code never imports it.
- **Pure: no GPU, no browser, no I/O.**

The trades and the rules for the whole repository: [where the domain code lives](../../../docs/contribute/domain.md).
