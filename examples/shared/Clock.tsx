/** The examples' clock (`clock.ts`) as a React component: `hour` its state, `label` before its time */

import { useEffect, useRef } from 'react';
import { clock } from './clock.ts';

export const Clock = ({ hour, label, onChange }: { hour: number; label: string; onChange: (hour: number) => void }) => {
  const parent = useRef<HTMLDivElement>(null);
  const latest = useRef({ hour, label, onChange });
  const made = useRef<ReturnType<typeof clock>>(undefined);

  latest.current = { hour, label, onChange };
  useEffect(() => {
    if (!parent.current) return;

    const c = clock(parent.current, {
      hour: latest.current.hour,
      label: latest.current.label,
      onChange: (h) => latest.current.onChange(h),
    });

    made.current = c;

    return () => {
      c.destroy();
    };
  }, []);
  // An hour set from outside: the hands moved
  useEffect(() => {
    made.current?.set(hour);
  }, [hour]);

  return <div ref={parent} />;
};
