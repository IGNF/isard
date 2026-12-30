//! CCSDS lossless compression (CCSDS 121.0-B, the Adaptive Entropy Coder of libaec), as GRIB2's data template 5.42
//! packs the values (Météo-France's AROME, ECMWF's open data): the samples cut into blocks, each coded the way that
//! takes the fewest bits (a run of zero blocks, pairs of small values, values split into a unary high part and low
//! bits, or the values as they are), after a preprocessing that codes each sample as its difference from the one
//! before it, folded into a positive number. Written in Rust rather than bound to libaec (C), for one implementation in
//! the browser and natively.

/// How a stream was coded
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// Bits of a sample (1 to 32)
    pub bits: u8,
    /// Samples of a block (8, 16, 32 or 64)
    pub block: usize,
    /// Blocks between two reference samples (libaec's RSI)
    pub interval: usize,
    /// libaec's `AEC_DATA_PREPROCESS`: the samples coded as their folded differences from the one before
    pub preprocess: bool,
    /// libaec's `AEC_RESTRICTED`: shorter block identifiers for samples of 4 bits or fewer
    pub restricted: bool,
    /// libaec's `AEC_PAD_RSI`: each reference interval padded to a whole octet
    pub pad: bool,
}

/// libaec's flag `AEC_DATA_PREPROCESS`, as GRIB2 gives its flags (octet 22 of section 5)
pub const PREPROCESS: u8 = 8;
/// libaec's flag `AEC_RESTRICTED`
pub const RESTRICTED: u8 = 16;
/// libaec's flag `AEC_PAD_RSI`
pub const PAD_RSI: u8 = 32;

/// Blocks of a segment, the most a run of zero blocks spans
const SEGMENT: usize = 64;
/// The run of zero blocks (its fundamental sequence plus one) meaning: up to the end of the segment (or of the
/// reference interval), the "remainder of segment"
const ROS: usize = 5;

/// `count` samples decoded from `data`, as unsigned integers of `bits` bits
///
/// # Errors
///
/// When the parameters are out of range, the data ends before `count` samples or holds a code no encoder writes
pub fn decode(data: &[u8], options: Options, count: usize) -> Result<Vec<u32>, String> {
    let (mapped, references) = entropy_decode(data, options, count)?;

    if options.preprocess {
        unmap(&mapped, &references, options.bits)
    } else {
        Ok(mapped)
    }
}

/// The coded samples (after the preprocessing, if any) and where each reference interval starts among them
fn entropy_decode(data: &[u8], options: Options, count: usize) -> Result<(Vec<u32>, Vec<usize>), String> {
    let Options {
        bits,
        block,
        interval,
        preprocess,
        restricted,
        pad,
    } = options;

    if !(1..=32).contains(&bits) || block == 0 || interval == 0 {
        return Err("CCSDS: bad parameters".into());
    }

    let id_len = id_length(bits, restricted);
    let uncompressed = (1u32 << id_len) - 1;

    // At most a segment of zero blocks for each few bits: more samples than that cannot be in the data
    if count > data.len().saturating_mul(8).saturating_mul(SEGMENT * block) {
        return Err("CCSDS: more samples than the data can hold".into());
    }

    let mut reader = Reader::new(data);
    let mut mapped: Vec<u32> = Vec::with_capacity(count.min(data.len() * 8));
    // Where each reference interval starts in `mapped` (its first sample the reference itself)
    let mut references: Vec<usize> = Vec::new();

    while mapped.len() < count {
        references.push(mapped.len());

        let mut blocks = 0;

        while blocks < interval && mapped.len() < count {
            // The first block of an interval carries the reference sample, as it is, in place of its first value:
            // after the identifier, and for the low entropy options after the bit that picks one of them
            let reference = preprocess && blocks == 0;
            let id = reader.read(id_len)?;
            let low = if id == 0 { Some(reader.read(1)?) } else { None };

            if reference {
                mapped.push(reader.read(bits)?);
            }

            let first = usize::from(reference);

            match low {
                Some(0) => {
                    let run = zero_run(&mut reader, blocks, interval)?;
                    let zeros = run * block - first;

                    mapped.extend(std::iter::repeat_n(0, zeros.min(count.saturating_sub(mapped.len()))));
                    blocks += run;
                    continue;
                }
                Some(_) => second_extension(&mut reader, &mut mapped, first, block)?,
                None if id == uncompressed => {
                    for _ in first..block {
                        mapped.push(reader.read(bits)?);
                    }
                }
                None => split(&mut reader, &mut mapped, first, block, (id - 1) as u8)?,
            }
            blocks += 1;
        }
        if pad {
            reader.bit = reader.bit.div_ceil(8) * 8;
        }
    }
    mapped.truncate(count);

    Ok((mapped, references))
}

/// The block identifier's length: the larger the samples, the more ways to code a block
fn id_length(bits: u8, restricted: bool) -> u8 {
    match bits {
        17.. => 5,
        9..=16 => 4,
        _ if restricted && bits <= 2 => 1,
        _ if restricted && bits <= 4 => 2,
        _ => 3,
    }
}

/// A run of zero blocks (`blocks` of the interval read already): one more than the fundamental sequence says, past
/// ROS one less; ROS itself, up to the end of the segment
fn zero_run(reader: &mut Reader, blocks: usize, interval: usize) -> Result<usize, String> {
    let fs = reader.unary()? as usize;

    Ok(match fs + 1 {
        ROS => (SEGMENT - blocks % SEGMENT).min(interval - blocks),
        n if n > ROS => n - 1,
        n => n,
    })
}

/// A block's samples from `first` on in the second extension: pairs of samples (a, b) coded as one number
/// (a + b)(a + b + 1) / 2 + b; in the reference block the first pair's first is the reference
fn second_extension(reader: &mut Reader, mapped: &mut Vec<u32>, first: usize, block: usize) -> Result<(), String> {
    let mut i = first;

    while i < block {
        let m = reader.unary()?;
        let sum = (((8.0 * f64::from(m) + 1.0).sqrt() - 1.0) / 2.0).floor() as u32;
        // The floating root may land one off: the sum whose triangle holds m
        let sum = (sum.saturating_sub(1)..=sum + 1)
            .rev()
            .find(|s| s * (s + 1) / 2 <= m)
            .ok_or("CCSDS: bad second extension")?;
        let second = m - sum * (sum + 1) / 2;

        if i.is_multiple_of(2) {
            mapped.push(sum.checked_sub(second).ok_or("CCSDS: bad second extension")?);
            i += 1;
        }
        mapped.push(second);
        i += 1;
    }

    Ok(())
}

/// A block's samples from `first` on split: `k` low bits each, after the unary high parts of the whole block
fn split(reader: &mut Reader, mapped: &mut Vec<u32>, first: usize, block: usize, k: u8) -> Result<(), String> {
    let high = (first..block).map(|_| reader.unary()).collect::<Result<Vec<_>, _>>()?;

    for h in high {
        mapped.push((h << k) | reader.read(k)?);
    }

    Ok(())
}

/// The preprocessing undone: each sample from the one before it and its folded difference, from each reference
fn unmap(mapped: &[u32], references: &[usize], bits: u8) -> Result<Vec<u32>, String> {
    let count = mapped.len();
    let max = if bits == 32 { u32::MAX } else { (1u32 << bits) - 1 };
    let mut out = Vec::with_capacity(count);
    let mut starts = references.iter().peekable();
    let mut last = 0u32;

    for (i, &coded) in mapped.iter().enumerate() {
        if starts.peek() == Some(&&i) {
            starts.next();
            last = coded;
            out.push(coded);
            continue;
        }

        let (x, delta) = (i64::from(last), i64::from(coded));
        // The room from the prediction to the nearer end of the range
        let room = x.min(i64::from(max) - x);
        let value = if delta <= 2 * room {
            if delta % 2 == 0 {
                x + delta / 2
            } else {
                x - (delta + 1) / 2
            }
        } else if room == x {
            // Nearer the bottom: past the folded range, upwards only
            delta
        } else {
            i64::from(max) - delta
        };

        last = u32::try_from(value).map_err(|_| "CCSDS: a sample out of its range")?;
        out.push(last);
    }

    Ok(out)
}

/// Bits read from the top of each octet down, a word at a time
struct Reader<'a> {
    data: &'a [u8],
    bit: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, bit: 0 }
    }

    /// The next `n` bits (32 at most)
    fn read(&mut self, n: u8) -> Result<u32, String> {
        let n = usize::from(n);

        if n == 0 {
            return Ok(0);
        }
        if self.bit + n > self.data.len() * 8 {
            return Err("CCSDS: data past its end".into());
        }

        // The 8 octets from the current one (zeros past the end), the bits wanted at their top
        let at = self.bit / 8;
        let word = (0..8).fold(0u64, |w, k| {
            (w << 8) | u64::from(self.data.get(at + k).copied().unwrap_or(0))
        });
        let value = (word << (self.bit % 8)) >> (64 - n);

        self.bit += n;

        Ok(value as u32)
    }

    /// A fundamental sequence: the zeros before the next one
    fn unary(&mut self) -> Result<u32, String> {
        let mut zeros = 0u32;

        loop {
            let at = self.bit / 8;
            let byte = *self.data.get(at).ok_or("CCSDS: data past its end")?;
            let rest = byte << (self.bit % 8);

            if rest == 0 {
                let skipped = 8 - self.bit % 8;

                zeros += skipped as u32;
                self.bit += skipped;
                continue;
            }

            let lead = rest.leading_zeros();

            zeros += lead;
            self.bit += lead as usize + 1;

            return Ok(zeros);
        }
    }
}

#[cfg(test)]
mod tests {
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
    fn the_restricted_set_shortens_the_identifiers_of_samples_of_4_bits_or_fewer() {
        // CCSDS 121.0-B, table 3-1 (restricted set): samples of 1 or 2 bits, identifiers of 1 bit
        let mut w = Writer::default();
        let restricted = |bits: u8| Options {
            bits,
            restricted: true,
            ..OPTIONS
        };

        // Uncompressed: 1
        w.put(1, 1);
        for v in [1, 2, 3, 0] {
            w.put(v, 2);
        }
        // Second extension: 0, then 1; the pairs (1, 1) = 2·3/2 + 1 = 4 and (0, 1) = 1·2/2 + 1 = 2
        w.put(0, 1);
        w.put(1, 1);
        for m in [4, 2] {
            w.unary(m);
        }

        assert_eq!(decode(&w.out, restricted(2), 8).unwrap(), [1, 2, 3, 0, 1, 1, 0, 1]);

        // Samples of 3 or 4 bits, identifiers of 2: 3 uncompressed, 2 split with k = 1
        let mut w = Writer::default();

        w.put(3, 2);
        for v in [9, 15, 0, 4] {
            w.put(v, 4);
        }
        w.put(2, 2);
        for h in [1, 0, 2, 0] {
            w.unary(h);
        }
        for l in [1, 1, 0, 0] {
            w.put(l, 1);
        }

        assert_eq!(decode(&w.out, restricted(4), 8).unwrap(), [9, 15, 0, 4, 3, 1, 4, 0]);

        // Samples of 5 bits: 3 bits as in the basic set, 7 uncompressed
        let mut w = Writer::default();

        w.put(7, 3);
        for v in [17, 1, 2, 31] {
            w.put(v, 5);
        }

        assert_eq!(decode(&w.out, restricted(5), 4).unwrap(), [17, 1, 2, 31]);
    }

    #[test]
    fn a_padded_reference_interval_ends_on_a_whole_octet() {
        // An interval of one block: 3 + 4 × 8 bits, then 5 of padding
        let mut w = Writer::default();
        let options = Options { interval: 1, ..OPTIONS };

        for block in [[10, 20, 30, 40], [50, 60, 70, 80]] {
            w.put(7, 3);
            for v in block {
                w.put(v, 8);
            }
            w.put(0, 5);
        }

        assert_eq!(w.out.len(), 2 * 5);
        assert_eq!(
            decode(&w.out, Options { pad: true, ..options }, 8).unwrap(),
            [10, 20, 30, 40, 50, 60, 70, 80]
        );
    }

    /// An uncompressed block, a run of zero blocks of fundamental sequence `run`, an uncompressed block again: how many
    /// zeros lie between them
    fn zeros_of_a_run(run: u32, interval: usize) -> usize {
        let mut w = Writer::default();
        let block = |w: &mut Writer| {
            w.put(7, 3);
            for v in [1, 2, 3, 4] {
                w.put(v, 8);
            }
        };

        block(&mut w);
        w.put(0, 3);
        w.put(0, 1);
        w.unary(run);
        block(&mut w);

        // Samples asked for one more at a time until the last block's first, 1, comes: a count is not known beforehand
        let options = Options { interval, ..OPTIONS };
        let samples = (5..4 * 130)
            .map(|count| decode(&w.out, options, count).expect("samples"))
            .find(|samples| samples[4..].contains(&1))
            .expect("the last block");

        assert_eq!(samples[..4], [1, 2, 3, 4]);

        samples.len() - 5
    }

    #[test]
    fn a_run_of_zero_blocks_is_counted_or_goes_to_the_end_of_its_segment() {
        // CCSDS 121.0-B, table 3-2: the sequences 1, 01, 001, 0001 are 1 to 4 blocks, 00001 the remainder of the
        // segment of 64 blocks, 000001 five blocks and so on. Blocks of 4 samples, one read before the run
        assert_eq!(zeros_of_a_run(0, 128), 4);
        assert_eq!(zeros_of_a_run(3, 128), 4 * 4);
        assert_eq!(zeros_of_a_run(4, 128), 63 * 4);
        assert_eq!(zeros_of_a_run(5, 128), 5 * 4);
        assert_eq!(zeros_of_a_run(6, 128), 6 * 4);
        // A reference interval that ends before its segment ends the run
        assert_eq!(zeros_of_a_run(4, 10), 9 * 4);
    }

    #[test]
    fn past_the_end_is_an_error() {
        assert!(decode(&[0xff], OPTIONS, 8).is_err());
        assert!(decode(&[], Options { bits: 0, ..OPTIONS }, 1).is_err());
    }
}
