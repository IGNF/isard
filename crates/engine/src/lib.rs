//! isard's engine without a GPU: what both renderers drive (`isard-wgpu`, `isard-metal`), being filled step by step
//! (#538). For now its host: the clock, the tasks, the warnings, the network and the decoded images, in a browser
//! (`host::web`) and natively (`host::native`); a renderer copies an image into its textures its own way.

pub mod host;
