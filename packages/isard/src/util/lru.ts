/**
 * A cache keeping its most recently used entries (the decoded tiles and images of the workers, the source tiles of a
 * reprojection, the labels of the vector tiles): a `Map` in order of use, the least recent dropped past `capacity`.
 * Each entry weighs 1 unless weighed otherwise (`weigh`: the decoded tiles by their bytes), the capacity then a total
 * weight; the most recent entry is kept whatever it weighs.
 */
export class Lru<K, V> {
  private readonly entries = new Map<K, V>();
  /** The weights other than 1 */
  private readonly weights = new Map<K, number>();
  private total = 0;

  /** `evict`: told of each entry dropped for room (not of those deleted) */
  constructor(
    public capacity: number,
    private readonly evict?: (value: V, key: K) => void,
  ) {}

  get size(): number {
    return this.entries.size;
  }

  /** The value of a key, now the most recently used; undefined if absent */
  get(key: K): V | undefined {
    const value = this.entries.get(key);

    if (value !== undefined) {
      this.entries.delete(key);
      this.entries.set(key, value);
    }

    return value;
  }

  /** Whether a key is kept, without using it */
  has(key: K): boolean {
    return this.entries.has(key);
  }

  /** Adds or replaces a value, the most recently used; drops the least recent ones past the capacity */
  set(key: K, value: V): void {
    this.delete(key);
    this.entries.set(key, value);
    this.total += 1;
    this.trim();
  }

  /** Weighs a kept entry (its place in the order of use kept); drops the least recent ones past the capacity */
  weigh(key: K, weight: number): void {
    if (!this.entries.has(key)) return;
    this.total += weight - (this.weights.get(key) ?? 1);
    this.weights.set(key, weight);
    this.trim();
  }

  delete(key: K): boolean {
    if (!this.entries.has(key)) return false;
    this.total -= this.weights.get(key) ?? 1;
    this.weights.delete(key);

    return this.entries.delete(key);
  }

  /** Drops the least recent entries past the capacity, the most recent kept */
  private trim(): void {
    for (const [oldest, old] of this.entries) {
      if (this.total <= this.capacity || this.entries.size <= 1) break;
      this.delete(oldest);
      this.evict?.(old, oldest);
    }
  }

  /** The values, least recently used first */
  values(): IterableIterator<V> {
    return this.entries.values();
  }

  clear(): void {
    this.entries.clear();
    this.weights.clear();
    this.total = 0;
  }
}
