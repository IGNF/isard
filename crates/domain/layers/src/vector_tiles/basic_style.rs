//! A plain MapLibre style for vector tiles known only by their layers' names (a `PMTiles` archive's `vector_layers`,
//! an `MBTiles` file's metadata): each layer's polygons filled, its lines and outlines stroked and its points as
//! circles, a color per layer, the `name` of points as labels above all

use serde_json::{Value, json};

/// The colors of the layers, in turn
const COLORS: [&str; 8] = [
    "#2f6fd1", "#d1495b", "#2a9d8f", "#e9a03b", "#7b5ea7", "#5c7a29", "#c8553d", "#3d8eb9",
];

/// The style of `layers`, its one vector source `data` made of `source`'s fields (`url`: a `TileJSON` or
/// `pmtiles://…`, or `tiles`, `minzoom`, `maxzoom`)
#[must_use]
pub fn basic_style(source: &serde_json::Map<String, Value>, layers: &[String]) -> Value {
    let drawn = layers.iter().zip(COLORS.iter().cycle()).flat_map(|(name, color)| {
        [
            json!({ "id": format!("{name}-fill"), "type": "fill", "source": "data", "source-layer": name,
                "paint": { "fill-color": color, "fill-opacity": 0.18 } }),
            json!({ "id": format!("{name}-line"), "type": "line", "source": "data", "source-layer": name,
                "paint": { "line-color": color, "line-width": 1.2 } }),
            json!({ "id": format!("{name}-circle"), "type": "circle", "source": "data", "source-layer": name,
                "paint": { "circle-color": color, "circle-radius": 3.5, "circle-stroke-color": "#fff",
                    "circle-stroke-width": 1 } }),
        ]
    });
    let labels = layers.iter().map(|name| {
        json!({
            "id": format!("{name}-label"), "type": "symbol", "source": "data", "source-layer": name,
            "filter": ["all", ["==", ["geometry-type"], "Point"], ["has", "name"]],
            "layout": { "text-field": ["get", "name"], "text-size": 12, "text-offset": [0, 0.9],
                "text-anchor": "top" },
            "paint": { "text-color": "#1d2433", "text-halo-color": "#fff", "text-halo-width": 1.5 },
        })
    });
    let mut data = serde_json::Map::from_iter([("type".to_owned(), json!("vector"))]);

    data.extend(source.clone());

    json!({
        "version": 8,
        "sources": { "data": data },
        "layers": drawn.chain(labels).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_layer_is_drawn_in_its_color_and_labelled_last() {
        let source = serde_json::Map::from_iter([("url".to_owned(), json!("pmtiles://a.pmtiles"))]);
        let names: Vec<String> = (0..9).map(|i| format!("l{i}")).collect();
        let style = basic_style(&source, &names);
        let layers = style["layers"].as_array().unwrap();

        assert_eq!(
            style["sources"]["data"],
            json!({ "type": "vector", "url": "pmtiles://a.pmtiles" })
        );
        assert_eq!(layers.len(), 9 * 4);
        assert_eq!(layers[0]["id"], "l0-fill");
        // The ninth layer takes the first color again
        assert_eq!(layers[8 * 3]["paint"]["fill-color"], "#2f6fd1");
        assert_eq!(layers[9 * 3]["id"], "l0-label");
    }
}
