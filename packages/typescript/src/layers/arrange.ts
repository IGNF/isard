/** The map's layers put in an order declared for some of them (a description's, a notebook's, React's components') */
import type { Layer } from './layers.ts';

/** The map's layers, bottom first, moved on the map as in this copy */
class Stack {
  constructor(private readonly layers: Layer[]) {}

  has(layer: Layer): boolean {
    return this.layers.includes(layer);
  }

  isOver(layer: Layer, other: Layer): boolean {
    return this.layers.indexOf(layer) > this.layers.indexOf(other);
  }

  /** Puts a layer right over another: under it, then the other under the layer */
  putOver(layer: Layer, other: Layer): void {
    layer.moveBefore(other);
    other.moveBefore(layer);
    this.layers.splice(this.layers.indexOf(layer), 1);
    this.layers.splice(this.layers.indexOf(other) + 1, 0, layer);
  }
}

/**
 * Puts `wanted` (bottom first) in that order among `current`, the map's layers, bottom first. From the bottom up, a layer
 * already over the one declared before it stays where it is: under a vector basemap's labels, or over them (texts). One
 * that is under it goes right over it
 */
export const arrange = (current: readonly Layer[], wanted: readonly Layer[]): void => {
  const stack = new Stack([...current]);
  const layers = [...new Set(wanted)].filter((layer) => stack.has(layer));

  layers.forEach((layer, i) => {
    const below = layers[i - 1];

    if (below && !stack.isOver(layer, below)) stack.putOver(layer, below);
  });
};

/**
 * Puts one layer over `below` and under `above`, the layers declared around it, and moves no other: one the page moved
 * by hand (`moveBefore`) stays where it was put
 */
export const arrangeOne = (
  current: readonly Layer[],
  layer: Layer,
  { below, above }: { below?: Layer | undefined; above?: Layer | undefined },
): void => {
  const stack = new Stack([...current]);

  if ((!below || stack.isOver(layer, below)) && (!above || stack.isOver(above, layer))) return;
  if (below) stack.putOver(layer, below);
  else layer.moveBefore(above);
};
