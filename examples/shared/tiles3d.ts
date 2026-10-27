/** The 3D Tiles features examples' thematic map: each building colored by its height (its batch table's `Height`) */

/** Classes of height, metres: up to (excluded) and their color, the highest last */
export const HEIGHT_CLASSES: [upTo: number, color: string][] = [
  [9, '#fde725'],
  [10.5, '#5ec962'],
  [12, '#21918c'],
  [Number.POSITIVE_INFINITY, '#3b528b'],
];

/** A building's color by its height; none without one (the layer's color) */
export const heightColor = (properties: Record<string, unknown>): string | undefined => {
  const height = properties.Height;

  return typeof height === 'number' ? HEIGHT_CLASSES.find(([upTo]) => height < upTo)?.[1] : undefined;
};

/** The classes as a legend's labels: `< 9 m`, `9–10.5 m`, …, `≥ 12 m` */
export const heightLegend = (): [label: string, color: string][] =>
  HEIGHT_CLASSES.map(([upTo, color], i) => {
    const from = HEIGHT_CLASSES[i - 1]?.[0];

    if (from === undefined) return [`< ${upTo} m`, color];

    return [Number.isFinite(upTo) ? `${from}–${upTo} m` : `≥ ${from} m`, color];
  });
