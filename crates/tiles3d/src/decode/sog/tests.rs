use super::*;

/// A zip of one stored entry, as SOG writes them
fn zip(name: &str, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let header = |out: &mut Vec<u8>, signature: u32, central: bool| {
        out.extend(signature.to_le_bytes());
        if central {
            out.extend([20, 0]);
        }
        out.extend([20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        out.extend((data.len() as u32).to_le_bytes());
        out.extend((data.len() as u32).to_le_bytes());
        out.extend((name.len() as u16).to_le_bytes());
        out.extend([0, 0]);
    };

    header(&mut out, LOCAL, false);
    out.extend(name.as_bytes());
    out.extend(data);

    let directory = out.len();

    header(&mut out, CENTRAL, true);
    out.extend([0; 14]);
    out.extend(name.as_bytes());

    let size = out.len() - directory;

    out.extend(END.to_le_bytes());
    out.extend([0, 0, 0, 0, 1, 0, 1, 0]);
    out.extend((size as u32).to_le_bytes());
    out.extend((directory as u32).to_le_bytes());
    out.extend([0, 0]);
    out
}

#[test]
fn reads_a_stored_zip() {
    let bytes = zip("meta.json", b"{\"version\":2}");
    let entries = entries(&bytes).unwrap();

    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].0, "meta.json");
    assert_eq!(entries[0].1, b"{\"version\":2}");
}

#[test]
fn keeps_the_far_splats_apart() {
    let mut centers: Vec<[f32; 3]> = (0..1000)
        .map(|i| [(i % 10) as f32, (i / 10 % 10) as f32, (i / 100) as f32])
        .collect();

    centers.push([5000.0, 0.0, 0.0]);

    let core = core(&centers);

    assert!(core[..1000].iter().all(|&c| c));
    assert!(!core[1000]);
}

#[test]
fn refuses_what_is_not_a_sog() {
    assert!(entries(b"PK\x03\x04 nothing else").is_err());
    assert!(decode(&zip("meta.json", b"{\"version\":1}")).is_err());
}
