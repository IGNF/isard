use super::*;

#[test]
fn a_handle_removed_names_nothing_until_released() {
    let mut store = Store::default();
    let a = store.insert("a");
    let b = store.insert("b");

    assert_eq!(store.remove(a), Some("a"));
    assert_eq!(store.remove(a), None);

    // Not given again before the lists are made again: a list still naming `a` finds nothing there
    let c = store.insert("c");

    assert_ne!(c, a);
    assert_eq!(store.get(a), None);
    assert_eq!(store.get(b), Some(&"b"));

    store.release();
    assert_eq!(store.insert("d"), a);
    assert_eq!(store.get(c), Some(&"c"));
}
