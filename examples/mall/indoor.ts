/**
 * The mall's indoor features as the TypeScript and React examples draw them: their kinds, the colors of the shops by
 * what they sell, how high each rises over its floor, the floors stacked apart or one alone.
 */

/** An indoor feature: a room (a shop's floor) and its walls (a partition), an area or a corridor, a wall or a pillar,
 * or a floor's plate */
export interface Indoor {
  kind: 'room' | 'partition' | 'area' | 'corridor' | 'wall' | 'column' | 'level';
  /** Its lowest and highest floors */
  level: number;
  top: number;
  /** A shop on several floors (one feature on each): its lowest and highest; its name and what it sells (its floor and its walls) */
  floors?: [number, number];
  category?: 'fashion' | 'food' | 'services' | 'leisure' | 'shop' | 'vacant' | 'other';
  name?: string;
  what?: string;
}

/** A floor shown alone, or all of them stacked apart */
export type Floor = number | 'all';

/** The floors, from the top down */
export const FLOORS = [2, 1, 0, -1, -2];
const LOWEST = -2;

/** The colors of the shops by what they sell */
export const CATEGORIES: Record<NonNullable<Indoor['category']>, [label: string, color: string]> = {
  fashion: ['Fashion and beauty', '#e7a1b6'],
  food: ['Food and drink', '#f0b05a'],
  services: ['Services and health', '#7cb6d6'],
  leisure: ['Leisure, home, culture', '#98c475'],
  shop: ['Other shops', '#b9a8e0'],
  vacant: ['Vacant', '#d6d2ca'],
  other: ['Other rooms', '#cfcac0'],
};

/** The cameras of a floor alone and of the floors stacked (further and higher) */
export const CAMERAS = {
  floor: { center: [2.2368, 48.8905] as [number, number], zoom: 17.3, pitch: 50, bearing: -20 },
  all: { center: [2.2378, 48.8907] as [number, number], zoom: 16.4, pitch: 60, bearing: -20 },
};

/** Metres between two floors stacked apart, how thick a slab is */
const STACKED = 22;
const SLAB = 0.4;
/** What rises over a floor, metres: a shop's floor, its walls, the mall's walls and pillars; the rest a slab */
const OWN: Partial<Record<Indoor['kind'], number>> = { room: 0.6, partition: 3, wall: 3.6, column: 3.6 };

/** A color a little darker: a shop's walls around its floor */
const darker = (hex: string) =>
  `#${[1, 3, 5]
    .map((i) =>
      Math.round(Number.parseInt(hex.slice(i, i + 2), 16) * 0.8)
        .toString(16)
        .padStart(2, '0'),
    )
    .join('')}`;

/** The corridors' and open areas' slabs, over the floor's plate */
const paved = ({ kind }: Indoor) => kind === 'area' || kind === 'corridor';

/** The style of the indoor features with `floor` shown: where each stands and how high it rises, its color, whether
 * it is shown */
export const indoorStyle = (floor: Floor) => {
  const stacked = floor === 'all';
  // A floor alone on the ground, else stacked over the lowest one
  const at = (level: number) => (stacked ? (level - LOWEST) * STACKED : 0);

  return {
    // Stacked apart, the floors' plates thick enough to see as floors
    base: (p: Indoor) => at(p.level) + (paved(p) ? SLAB : 0) - (stacked && p.kind === 'level' ? 2.5 : 0),
    height: (p: Indoor) => at(p.level) + (paved(p) ? 2 * SLAB : (OWN[p.kind] ?? SLAB)),
    filter: stacked ? undefined : (p: Indoor) => p.level <= floor && p.top >= floor,
  };
};

export const indoorColor = ({ kind, category }: Indoor): string => {
  if (kind === 'room') return CATEGORIES[category ?? 'other'][1];
  if (kind === 'partition') return darker(CATEGORIES[category ?? 'other'][1]);
  if (kind === 'wall' || kind === 'column') return '#8d877e';
  if (kind === 'level') return '#dcd6cb';

  return '#ece7de';
};

/** A shop told: its name, what it sells, its floors */
export const describeShop = (p: Indoor): string => {
  const [lowest, highest] = p.floors ?? [p.level, p.top];
  const floors = highest > lowest ? `levels ${lowest} to ${highest}` : `level ${lowest}`;

  return `${p.name ?? 'A room'}${p.what ? `, ${p.what}` : ''} (${floors})`;
};
