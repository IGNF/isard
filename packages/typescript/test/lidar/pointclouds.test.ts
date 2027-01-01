/** Point clouds: the files of a cloud cut in tiles (their sources: the engine reads them), LiDAR HD's options */
import { describe, expect, test } from 'bun:test';
import { lidarHd, lidarHdFiles, vpcFiles } from '../../src/generated/lidar/pointclouds.ts';

describe('a cloud cut in tiles: files the engine reads (`isard_layers::lidar::files`)', () => {
  test("a VPC's options: its URL or itself as the files, read by the engine", () => {
    const vpc = {
      type: 'FeatureCollection' as const,
      features: [{ bbox: [2.3, 48.8, 2.31, 48.81], assets: { data: { href: 'https://h.org/a.copc.laz' } } }],
    };

    expect(vpcFiles('survey/all.vpc')).toEqual({ files: { vpc: 'survey/all.vpc' } });
    expect(vpcFiles(vpc, { minZoom: 12 })).toEqual({ files: { vpc }, minZoom: 12 });
  });

  test("LiDAR HD's: the engine's own source, by classes with EDL", () => {
    expect(lidarHdFiles).toEqual({ lidarHd: true });
    expect(lidarHd()).toMatchObject({ files: lidarHdFiles, colorBy: 'classification', edl: true });
  });
});
