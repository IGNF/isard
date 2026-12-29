/** The map's layers put in an order declared for some of them (a description's, a notebook's, React's components') */
import type { Layer } from './layers.ts';

/** The most of `places` that already rise from the first to the last: the indices to keep, the others to be moved */
const rising = (places: readonly number[]): Set<number> => {
  // For each index, how many can be kept from it on, and the one kept after it
  const count = places.map(() => 1);
  const after = places.map(() => -1);

  places.forEach((_, back) => {
    const from = places.length - 1 - back;

    for (let to = places.length - 1; to > from; to--) {
      if ((places[to] ?? 0) > (places[from] ?? 0) && (count[to] ?? 0) + 1 > (count[from] ?? 0)) {
        count[from] = (count[to] ?? 0) + 1;
        after[from] = to;
      }
    }
  });

  const kept = new Set<number>();

  for (let at = count.lastIndexOf(Math.max(...count)); at >= 0; at = after[at] ?? -1) kept.add(at);

  return kept;
};

/**
 * Puts `wanted` (bottom first) in that order among `current`, the map's layers, bottom first. Those already in order
 * are not moved: a layer stays under a vector basemap's labels, or over them, where it was added. A layer out of its
 * place goes right over the one it follows, or under the next one if it is the first
 */
export const arrange = (current: readonly Layer[], wanted: readonly Layer[]): void => {
  const placeOf = new Map(current.map((layer, place) => [layer, place]));
  const layers = wanted.filter((layer) => placeOf.has(layer));
  const places = layers.map((layer) => placeOf.get(layer) ?? 0);

  if (places.every((place, i) => i === 0 || place > (places[i - 1] ?? 0))) return;

  const kept = rising(places);

  layers.forEach((layer, i) => {
    if (kept.has(i)) return;

    const below = layers[i - 1];

    if (below) {
      // Right over it: under it, then it under the layer
      layer.moveBefore(below);
      below.moveBefore(layer);
    } else {
      layer.moveBefore(layers.find((_, k) => kept.has(k)));
    }
  });
};
