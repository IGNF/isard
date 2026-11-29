/**
 * What the characterization of a vector tile's styles compares (`tests/fixtures/vector-tile-styles.json`): per
 * sublayer, the texels the engine draws its features with (`TEXELS` per feature, the four floats of each, in the order
 * the vector tiles' shader reads them), as sums over its features. Computed the same way from the former evaluation,
 * by `scripts/test/vector-tile-styles-fixture.ts`, and by the Rust test of the one that replaced it
 * (`crates/domain/layers/tests/vector_tile_styles.rs`).
 *
 * Per sublayer and per float of the texels: `sum`, the sum over its features; `weighted`, each feature's value times
 * its rank in the sublayer plus one (an order changed shows); `magnitude`, the same with the value's absolute value (the
 * scale a tolerance is taken of).
 */

/** Texels per feature the vector tiles' shader reads */
export const TEXELS = 7;
/** Floats per feature: four a texel */
export const FLOATS = TEXELS * 4;

export interface SublayerSums {
  sublayer: number;
  features: number;
  sum: number[];
  weighted: number[];
  magnitude: number[];
}

/** The sums of a tile's texels (`FLOATS` per feature), per sublayer of its features (`sublayer`, in their order) */
export const sublayerSums = (texels: ArrayLike<number>, sublayer: ArrayLike<number>): SublayerSums[] => {
  const out = new Map<number, SublayerSums>();

  for (let f = 0; f < sublayer.length; f += 1) {
    const s = sublayer[f] ?? 0;
    const sums = out.get(s) ?? {
      sublayer: s,
      features: 0,
      sum: new Array<number>(FLOATS).fill(0),
      weighted: new Array<number>(FLOATS).fill(0),
      magnitude: new Array<number>(FLOATS).fill(0),
    };
    const rank = sums.features + 1;

    for (let k = 0; k < FLOATS; k += 1) {
      const v = texels[f * FLOATS + k] ?? 0;

      sums.sum[k] = (sums.sum[k] ?? 0) + v;
      sums.weighted[k] = (sums.weighted[k] ?? 0) + rank * v;
      sums.magnitude[k] = (sums.magnitude[k] ?? 0) + rank * Math.abs(v);
    }
    sums.features = rank;
    out.set(s, sums);
  }

  return [...out.values()].sort((a, b) => a.sublayer - b.sublayer);
};
