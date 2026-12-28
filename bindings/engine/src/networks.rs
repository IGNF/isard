//! The network layer on wgpu: its page API (`bindings`) and its part of the frame. The layer itself, without a GPU, is
//! `isard-layers`' (`isard_layers::networks::layer`), drawn from its list by the renderer through the renderer's
//! `encode`; on flat ground, where half floats can be drawn into, its halo as a heat map laid under the lines, drawn off
//! the frame from the scene's stages.

mod bindings;

use isard_layers::networks::layer::NetworkLayer;
