//! What the former base adds to the renderer's draw lists (`isard_graphic_engine::renderer`), from its own camera and
//! tiles, which the renderer does not know: the camera's view as the modules read it (`view`), a layer's anchor over
//! the ground (`overlay`), the page's effects over the frame (`effect`).

pub mod effect;
pub mod overlay;
pub mod view;
