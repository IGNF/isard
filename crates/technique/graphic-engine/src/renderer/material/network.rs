//! Technique · materials: the steps of a network's lines, of their halo and of its heat map. It does not know what
//! the network is.

use super::step::over;
use isard_rhi::pipeline::{Blend, Compare, Stencil, Step};

/// The lines of a network, hidden by the hills, and picked the same way
pub(super) const NETWORK: [Step; 1] = [over(
    ("vertex", "fragment"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Alpha,
)];

pub(super) const PICK_NETWORK: [Step; 1] = [over(
    ("vertex", "fragment_pick"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Replace,
)];

/// The wide halo of a network's lines, drawn directly before them
pub(super) const NETWORK_HALO: [Step; 1] = [over(
    ("vertex", "fragment_halo"),
    Compare::LessEqual,
    Stencil::None,
    Blend::Alpha,
)];

/// A network's lines added into its heat map as weights, drawn thin (`Material::NetworkHeat`)
pub(super) const NETWORK_HEAT: [Step; 1] = [Step {
    vertex: "vertex",
    fragment: "fragment_heat",
    depth_write: false,
    compare: Compare::Always,
    stencil: Stencil::None,
    colors: true,
    blend: Blend::Sum,
}];

/// The heat map blurred into its other target, over the screen (`Material::HeatBlur`)
pub(super) const HEAT_BLUR: [Step; 1] = [Step {
    vertex: "vertex",
    fragment: "fragment_blur",
    depth_write: false,
    compare: Compare::Always,
    stencil: Stencil::None,
    colors: true,
    blend: Blend::Replace,
}];

/// The heat map laid over the frame, premultiplied, without testing or writing the frame's depth
/// (`Material::HeatLay`)
pub(super) const HEAT_LAY: [Step; 1] = [Step {
    vertex: "vertex",
    fragment: "fragment_lay",
    depth_write: false,
    compare: Compare::Always,
    stencil: Stencil::None,
    colors: true,
    blend: Blend::Premultiplied,
}];
