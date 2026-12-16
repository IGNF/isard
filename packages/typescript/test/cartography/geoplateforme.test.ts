/** The Géoplateforme's styles: LiDAR HD's footprints */
import { describe, expect, test } from 'bun:test';
import { LIDAR_HD_FOOTPRINTS } from '../../src/cartography/geoplateforme.ts';
import { isStyle } from '../../src/style/vectorstyle.ts';

describe('LIDAR_HD_FOOTPRINTS', () => {
  test('a style for each vector tiles of LiDAR HD: one vector source each, its layers on it', () => {
    Object.values(LIDAR_HD_FOOTPRINTS).forEach((style) => {
      const sources = Object.entries(style.sources);

      expect(isStyle(style)).toBe(true);
      // A style's tiles come from its first vector source: one only
      expect(sources).toHaveLength(1);
      expect(style.layers.every((layer) => layer.source === sources[0]?.[0])).toBe(true);
    });
    expect(LIDAR_HD_FOOTPRINTS.blocks.sources.blocks?.tiles?.[0]).toContain('IGNF_NUAGES-DE-POINTS-LIDAR-HD-chantier');
    expect(LIDAR_HD_FOOTPRINTS.tiles.sources.tiles?.tiles?.[0]).toContain('IGNF_NUAGES-DE-POINTS-LIDAR-HD-produit');
  });
});
