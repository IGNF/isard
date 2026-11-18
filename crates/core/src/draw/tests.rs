use super::*;

const SOLID: Material = Material::Blocks { translucent: false };
const TRANSLUCENT: Material = Material::Blocks { translucent: true };

#[test]
fn a_draw_keeps_its_ranges_and_an_empty_one_is_left_out() {
    let mut list = DrawList::default();

    list.clear(SOLID.passes());
    list.push(SOLID, (Handle(0), Handle(0)), &[(0, 6), (12, 30)]);
    list.push(SOLID, (Handle(1), Handle(1)), &[]);
    list.push(SOLID, (Handle(2), Handle(3)), &[(3, 9)]);

    let draws = list.draws();

    assert_eq!(draws.len(), 2);
    assert_eq!(list.ranges(&draws[0]), [(0, 6), (12, 30)]);
    assert_eq!((draws[1].mesh, draws[1].bindings), (Handle(2), Handle(3)));
    assert_eq!(list.ranges(&draws[1]), [(3, 9)]);
    assert_eq!(draws[1].instances, (0, 1));
}

#[test]
fn it_draws_in_its_passes_only_with_draws() {
    let mut list = DrawList::default();

    list.clear(Passes::NONE.with(Pass::Color).with(Pass::Pick));
    assert!(!list.draws_in(Pass::Color));
    list.push(SOLID, (Handle(0), Handle(0)), &[(0, 3)]);
    assert!(list.draws_in(Pass::Color));
    assert!(list.draws_in(Pass::Pick));
    assert!(!list.draws_in(Pass::Depth));
    assert!(!list.draws_in(Pass::Lights));

    list.clear(Passes::NONE);
    assert_eq!(list.draws(), []);
    assert!(!list.passes.has(Pass::Color));
}

#[test]
fn its_draws_come_in_runs_of_one_material() {
    let mut list = DrawList::default();

    list.clear(SOLID.passes());
    for (i, material) in [SOLID, SOLID, TRANSLUCENT, SOLID].into_iter().enumerate() {
        list.push(material, (Handle(i as u32), Handle(i as u32)), &[(0, 3)]);
    }

    let runs: Vec<(Material, usize)> = list.runs().map(|(m, draws)| (m, draws.len())).collect();

    assert_eq!(runs, [(SOLID, 2), (TRANSLUCENT, 1), (SOLID, 1)]);
}
