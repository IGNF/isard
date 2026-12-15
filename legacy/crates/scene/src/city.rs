//! The extrusion layer, now the target's (`isard_layers::city::extrusion`), named here only for `isard draws` until
//! the tools import it from there

/// Where the tools import it from today
pub mod extrusions {
    pub use isard_layers::city::extrusion::ExtrusionLayer;
}
