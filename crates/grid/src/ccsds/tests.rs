use super::*;

/// Bits written from the top of each octet down
#[derive(Default)]
struct Writer {
    out: Vec<u8>,
    bit: usize,
}

impl Writer {
    fn put(&mut self, value: u32, n: u8) {
        for k in (0..n).rev() {
            if self.bit.is_multiple_of(8) {
                self.out.push(0);
            }
            if (value >> k) & 1 == 1 {
                *self.out.last_mut().unwrap() |= 0x80 >> (self.bit % 8);
            }
            self.bit += 1;
        }
    }

    fn unary(&mut self, zeros: u32) {
        self.put(0, zeros as u8);
        self.put(1, 1);
    }
}

const OPTIONS: Options = Options {
    bits: 8,
    block: 4,
    interval: 2,
    preprocess: false,
    restricted: false,
    pad: false,
};

#[test]
fn each_way_of_coding_a_block_is_read() {
    let mut w = Writer::default();

    // Uncompressed (id 7 for 8-bit samples), then split with k = 2 (id 3): 5 = 1 << 2 | 1
    w.put(7, 3);
    for v in [10, 20, 30, 40] {
        w.put(v, 8);
    }
    w.put(3, 3);
    for h in [1, 0, 2, 0] {
        w.unary(h);
    }
    for l in [1, 3, 0, 2] {
        w.put(l, 2);
    }
    // Second extension (id 0, then 1): pairs (1, 2) = 3·4/2 + 2 = 8 and (0, 0) = 0
    w.put(0, 3);
    w.put(1, 1);
    for m in [8, 0] {
        w.unary(m);
    }
    // Zero blocks: a run of 1
    w.put(0, 3);
    w.put(0, 1);
    w.unary(0);

    let out = decode(&w.out, OPTIONS, 16).unwrap();

    assert_eq!(out, [10, 20, 30, 40, 5, 3, 8, 2, 1, 2, 0, 0, 0, 0, 0, 0]);
}

#[test]
fn the_preprocessing_is_undone_from_each_reference() {
    // Samples 100, 101, 99, 99 then 250, 255: folded differences +1 → 2, -2 → 3, 0 → 0, then a new interval
    let mut w = Writer::default();
    let options = Options {
        preprocess: true,
        interval: 1,
        ..OPTIONS
    };

    w.put(7, 3);
    w.put(100, 8);
    for v in [2, 3, 0] {
        w.put(v, 8);
    }
    // 250 then 255: the room up from 250 is 5, a difference of +5 folds to 10
    w.put(7, 3);
    w.put(250, 8);
    for v in [10, 0, 0] {
        w.put(v, 8);
    }

    assert_eq!(
        decode(&w.out, options, 8).unwrap(),
        [100, 101, 99, 99, 250, 255, 255, 255]
    );
}

#[test]
fn past_the_end_is_an_error() {
    assert!(decode(&[0xff], OPTIONS, 8).is_err());
    assert!(decode(&[], Options { bits: 0, ..OPTIONS }, 1).is_err());
}
