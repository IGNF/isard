/**
 * The performance report, shared by the examples: the scene measured (the Lille photomesh over the IGN orthophoto,
 * turning slowly: a map standing still draws nothing), and the report as lines for the panel. The report or its JSON
 * (React Native's page answers it as JSON): its layers are handles or `{ id, kind }`.
 */

export const CAMERA = { center: [3.0635, 50.6366] as [number, number], zoom: 17, pitch: 55, bearing: 30 };

export const PHOTOMESH = 'https://webimaging.lillemetropole.fr/externe/maillage/2020_mel_5cm/tileset.json';

/** Seconds a report records */
export const SECONDS = 4;

/** A turn of the camera in this long (ms): the frames the report measures */
export const TURN_MS = 120_000;

/** What the panel reads of a report */
export interface ReportLike {
  renderer: string;
  frames: {
    count: number;
    fps: number;
    interval: { mean: number; median: number; p95: number };
    cpuMs: { median: number };
  };
  gpu?: { ms: number; parts: { part: string; layer?: { id: number }; ms: number }[] };
  longTasks?: { count: number; ms: number };
  requests: { count: number; hosts: { host: string; requests: number; ms: { median: number } }[] };
  limit: { by: string; message: string };
  causes: { severity: string; message: string; remedy: string }[];
}

/** What holds the map back, as the panel names it */
const LIMITS: Record<string, string> = {
  gpu: 'the GPU',
  'main-thread': 'the main thread',
  network: 'the network',
  other: 'something else',
  none: 'nothing',
};

/** The panel's lines: what holds the map back, the frames, the GPU's costliest parts, the servers, the causes found */
export const reportLines = (report: ReportLike): { title: string; lines: string[] }[] => {
  const { frames, gpu, longTasks, requests, limit, causes } = report;

  return [
    { title: `Held back by: ${LIMITS[limit.by] ?? limit.by}`, lines: [limit.message] },
    {
      title: `Frames (${report.renderer})`,
      lines: [
        frames.fps > 0
          ? `${frames.fps} a second, ${frames.interval.mean} ms apart on average (${frames.interval.median} at the median, ${frames.interval.p95} at the 95th percentile)`
          : 'the map stood still: nothing drawn',
        `engine on the main thread: ${frames.cpuMs.median} ms a frame`,
        ...(longTasks ? [`long tasks: ${longTasks.count}, ${longTasks.ms.toFixed(0)} ms`] : []),
      ],
    },
    {
      title: gpu ? `GPU: ${gpu.ms} ms a frame` : 'GPU: not measured here',
      lines: (gpu?.parts ?? []).slice(0, 4).map((p) => `${p.part}${p.layer ? ` ${p.layer.id}` : ''}: ${p.ms} ms`),
    },
    {
      title: `Requests: ${requests.count}`,
      lines: requests.hosts.slice(0, 3).map((h) => `${h.host}: ${h.requests}, ${h.ms.median.toFixed(0)} ms median`),
    },
    {
      title: causes.length > 0 ? 'Causes' : 'Causes: none found',
      lines: causes.map((c) => `${c.severity}: ${c.message}. ${c.remedy}`),
    },
  ];
};

/** The report in a panel's element, a paragraph a section (the TypeScript and web component examples) */
export const showReport = (into: HTMLElement, report: ReportLike): void => {
  into.replaceChildren(
    ...reportLines(report).map(({ title, lines }) => {
      const p = document.createElement('p');
      const strong = document.createElement('strong');

      strong.textContent = title;
      p.append(strong, ...lines.flatMap((line) => [document.createElement('br'), line]));

      return p;
    }),
  );
};
