//! The page's tables of a point cloud's classes and ramp (`packages/typescript/src/lidar/pointclouds.ts`) are the
//! engine's (`isard_layers::lidar::style`)

use isard_layers::lidar::style::{CLASSIFICATIONS, ELEVATION_RAMP};

/// The page's source of the tables (`packages/typescript/src/lidar/pointclouds.ts`)
const PAGE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../packages/typescript/src/lidar/pointclouds.ts"
));

/// The page's table named `name`, its source
fn page_table(name: &str) -> &'static str {
    let from = PAGE.find(&format!("export const {name}")).expect("the page's table");
    let end = |close: &str| PAGE[from..].find(close).unwrap_or(PAGE.len());

    &PAGE[from..from + end("};").min(end("];"))]
}

/// The `#rrggbb` colors of the page's table named `name`, in order
fn page_colors(name: &str) -> Vec<String> {
    page_table(name)
        .split('\'')
        .filter(|part| part.starts_with('#') && part.len() == 7)
        .map(str::to_owned)
        .collect()
}

/// `#rrggbb`
fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

#[test]
fn the_pages_tables_are_these() {
    let classes: Vec<String> = CLASSIFICATIONS.iter().map(|(_, c)| hex(c.color)).collect();
    let ramp: Vec<String> = ELEVATION_RAMP.iter().map(|(_, c)| hex([c[0], c[1], c[2]])).collect();

    assert_eq!(page_colors("CLASSIFICATIONS"), classes);
    assert_eq!(page_colors("ELEVATION_RAMP"), ramp);

    let hidden = page_table("CLASSIFICATIONS").matches("visible: false").count();

    assert_eq!(hidden, CLASSIFICATIONS.iter().filter(|(_, c)| !c.visible).count());
}
