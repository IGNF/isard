# Systems crates

What touches the outside: the network, files, the real clock, threads, the GPU, the browser. Ports (traits without
implementation) and their implementations behind features. A systems crate depends on nothing else in `crates/`
(`scripts/lint/dependency-rule.ts`); only here do `js_sys`, `web_sys`, `std::net`, `std::fs` or a graphics API appear.

None yet: `isard-system` (the ports, the web's and native implementations) and `isard-rhi` (the graphics interface and
its backends) come here as they are ported, see [the target architecture](../../docs/contribute/target.md).
