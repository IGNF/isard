//! What the map asks of the scene's layers it holds (`isard_map::map::layers::Layer`): the links they let go of, the
//! raster draped on them, whether they are picked
use isard_graphic_engine::renderer::draw::Pass;
use isard_map::map::layers::Layer;

impl Layer for crate::city::extrusions::ExtrusionLayer {
    fn forget(&mut self, id: u32) {
        self.forget_network(id);
    }

    fn drape(&self) -> Option<u32> {
        self.drape.map(|d| d.raster)
    }

    fn pickable(&self) -> bool {
        self.list().passes.has(Pass::Pick)
    }
}

impl Layer for crate::data::circles::CircleLayer {
    fn pickable(&self) -> bool {
        self.list().passes.has(Pass::Pick)
    }
}

impl Layer for crate::city::volumes::VolumeLayer {
    fn pickable(&self) -> bool {
        self.list().passes.has(Pass::Pick)
    }
}

impl Layer for crate::data::lines::LineLayer {
    fn pickable(&self) -> bool {
        self.list().passes.has(Pass::Pick)
    }
}

impl Layer for crate::data::fills::FillLayer {}

impl Layer for crate::weather::flow::FlowLayer {}

impl Layer for crate::networks::network::NetworkLayer {
    fn pickable(&self) -> bool {
        self.list().passes.has(Pass::Pick)
    }
}

impl Layer for crate::cartography::symbols::SymbolLayer {}

impl Layer for crate::city::models::ModelLayer {
    fn drape(&self) -> Option<u32> {
        self.drape.map(|d| d.raster)
    }

    fn pickable(&self) -> bool {
        self.list().passes.has(Pass::Pick)
    }
}

impl Layer for crate::cartography::vectors::VectorLayer {
    fn drape(&self) -> Option<u32> {
        self.drape.map(|d| d.raster)
    }

    fn pickable(&self) -> bool {
        self.draw
    }
}

impl Layer for crate::custom::CustomLayer {
    fn pickable(&self) -> bool {
        crate::custom::CustomLayer::pickable(self)
    }
}
