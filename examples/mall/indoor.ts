/**
 * The mall's indoor features as the TypeScript and React examples draw them: their kinds, the colors of the shops by
 * what they sell, where each stands in the stack of floors and how high it rises, which ones show.
 */

/** An indoor feature: a floor's plate, an area or a corridor, a shop (its floor, `room`, and its walls, `partition`),
 * the mall's walls and pillars, a step of an escalator or a staircase between two floors, a lift, a facility (toilets,
 * information, an entrance…) */
export interface Indoor {
  kind:
    | 'level'
    | 'area'
    | 'corridor'
    | 'room'
    | 'partition'
    | 'wall'
    | 'column'
    | 'escalator'
    | 'steps'
    | 'elevator'
    | 'facility';
  /** Its lowest and highest floors */
  level: number;
  top: number;
  /** A shop on several floors (one feature on each): its lowest and highest; its name and what it sells */
  floors?: [number, number];
  category?: 'fashion' | 'food' | 'services' | 'leisure' | 'shop' | 'vacant' | 'other';
  name?: string;
  what?: string;
  /** A step of an escalator or a staircase: its number from the lower floor, of how many */
  step?: number;
  steps?: number;
  /** A facility's or a lift's label: `WC`, `Info`, `Entrance`, `ATM`, `Artwork`, `Water`, `Lift` */
  label?: string;
}

/** What shows: the floors hidden, the walls, the names */
export interface Shown {
  hidden: ReadonlySet<number>;
  walls: boolean;
  names: boolean;
}

/** The floors, from the top down */
export const FLOORS = [2, 1, 0, -1, -2];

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

/** The colors of the ways between floors and of the facilities */
export const WAYS: Record<string, [label: string, color: string]> = {
  escalator: ['Escalators', '#4f6278'],
  steps: ['Stairs', '#a39a8a'],
  Lift: ['Lifts', '#5aa0d8'],
  WC: ['Toilets', '#2f6fd1'],
  Info: ['Information', '#e58a1f'],
  Entrance: ['Entrances', '#2e8b57'],
};

/** The camera over the floors stacked */
export const CAMERA = { center: [2.2372, 48.8906] as [number, number], zoom: 17.3, pitch: 58, bearing: -20 };

/** Metres between two floors, a slab's thickness */
const STOREY = 7;
const SLAB = 0.3;
const LOWEST = -2;
/** Where a floor stands: the lowest on the ground, the others over it */
const at = (level: number) => (level - LOWEST) * STOREY;
/** The floor a feature stands on (a mezzanine on the nearest) */
const floorOf = (level: number) => Math.round(level);

/** Over the floor a feature stands on: its foot and its top, metres */
const rise = (p: Indoor): [number, number] => {
  switch (p.kind) {
    case 'level':
      return [0, SLAB];
    case 'area':
    case 'corridor':
      return [SLAB, SLAB + 0.15];
    case 'room':
      return [SLAB, SLAB + 0.3];
    case 'partition':
      return [SLAB, 3.3];
    case 'wall':
    case 'column':
      return [0, 3.6];
    case 'facility':
      return [SLAB, 2.2];
    default:
      return [0, 0];
  }
};

/** Where a feature stands: a step between its two floors, the rest over its floor */
export const indoorBase = (p: Indoor): number => {
  if (p.kind === 'escalator' || p.kind === 'steps') {
    return at(p.level) + ((p.step ?? 0) / (p.steps ?? 1)) * (at(p.top) - at(p.level)) + SLAB;
  }

  return at(p.level) + rise(p)[0];
};

/** How high a feature rises: a step to the next one, a lift through its floors, the rest over its floor */
export const indoorHeight = (p: Indoor): number => {
  if (p.kind === 'escalator' || p.kind === 'steps') {
    return at(p.level) + (((p.step ?? 0) + 1) / (p.steps ?? 1)) * (at(p.top) - at(p.level)) + SLAB + 0.4;
  }
  if (p.kind === 'elevator') return at(p.top) + 3.2;

  return at(p.level) + rise(p)[1];
};

/** Names over the shops' walls and the facilities */
export const nameHeight = (p: Indoor): number => at(p.level) + (p.kind === 'room' ? 3.6 : 2.6);

/** A color a little darker: a shop's walls around its floor */
const darker = (hex: string) =>
  `#${[1, 3, 5]
    .map((i) =>
      Math.round(Number.parseInt(hex.slice(i, i + 2), 16) * 0.8)
        .toString(16)
        .padStart(2, '0'),
    )
    .join('')}`;

export const indoorColor = (p: Indoor): string => {
  const shop = CATEGORIES[p.category ?? 'other'][1];

  switch (p.kind) {
    case 'room':
      return shop;
    case 'partition':
      return darker(shop);
    case 'wall':
    case 'column':
      return '#8d877e';
    case 'level':
      return '#dcd6cb';
    case 'escalator':
    case 'steps':
      return WAYS[p.kind]?.[1] ?? '#888888';
    case 'elevator':
      return WAYS.Lift?.[1] ?? '#888888';
    case 'facility':
      return WAYS[p.label ?? '']?.[1] ?? '#6d6d6d';
    default:
      return '#ece7de';
  }
};

/** Which features show: those of the floors shown (a way between floors while one of its floors shows), the walls
 * when they do */
export const indoorFilter =
  ({ hidden, walls }: Shown) =>
  (p: Indoor): boolean => {
    if (!walls && (p.kind === 'partition' || p.kind === 'wall' || p.kind === 'column')) return false;
    if (p.kind === 'escalator' || p.kind === 'steps' || p.kind === 'elevator') {
      return FLOORS.some((f) => f >= p.level && f <= p.top && !hidden.has(f));
    }

    return !hidden.has(floorOf(p.level));
  };

/** Which names show: the shops' and the facilities' of the floors shown, when the names do */
export const nameFilter = (shown: Shown) => {
  const show = indoorFilter({ ...shown, walls: true });

  return (p: Indoor): boolean => shown.names && show(p);
};

/** The text of a name: a shop's, a facility's label */
export const nameText = (p: Indoor): string => (p.kind === 'room' ? (p.name ?? '') : (p.label ?? ''));

/** The features named: the shops with a name, the facilities */
export const isNamed = (p: Indoor): boolean => (p.kind === 'room' && Boolean(p.name)) || p.kind === 'facility';

/** What a click on a feature tells: a shop, a facility, a way between floors; undefined for the rest */
export const describe = (p: Indoor): string | undefined => {
  if (p.kind === 'room' || p.kind === 'partition') {
    const [lowest, highest] = p.floors ?? [p.level, p.top];
    const floors = highest > lowest ? `levels ${lowest} to ${highest}` : `level ${lowest}`;

    return `${p.name ?? 'A shop'}${p.what ? `, ${p.what}` : ''} (${floors})`;
  }
  if (p.kind === 'escalator' || p.kind === 'steps') {
    return `${p.kind === 'escalator' ? 'Escalator' : 'Stairs'} from level ${p.level} to ${p.top}`;
  }
  if (p.kind === 'elevator') return `Lift, levels ${p.level} to ${p.top}`;
  if (p.kind === 'facility') {
    return `${WAYS[p.label ?? '']?.[0] ?? p.label}${p.name ? `: ${p.name}` : ''}, level ${p.level}`;
  }

  return undefined;
};
