# Systems crates

What touches the outside: the network, files, the real clock, threads, the GPU, the browser. Ports (traits without
implementation) and their implementations behind features. A systems crate depends on nothing else in `crates/`
(`scripts/lint/dependency-rule.ts`); only here do `js_sys`, `web_sys`, `std::net`, `std::fs` or a graphics API appear.

- [`system`](system/) (`isard-system`): the ports (`Fetch`, `Clock`, `Tasks`, `ImageDecode`, `VideoDecode`) and their
  implementations, the browser's (feature `web`) and the native one (feature `native`: the network and its cache on
  disk).
- [`rhi`](rhi/) (`isard-rhi`): the graphics interface and its backends, `wgpu` and `metal` as features.

Why the outside is behind ports: [the architecture decisions](../../docs/contribute/decisions.md).
