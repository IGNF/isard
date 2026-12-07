/** `useFrame`: a callback at each of the browser's frames while a component is mounted */

import { useEffect, useRef } from 'react';

/** Calls `callback` at each of the browser's frames while mounted (an animation: a turning globe, a scene of your
 * own), with the frame's time in milliseconds; the callback may change at each render */
export const useFrame = (callback: (time: number) => void): void => {
  const latest = useRef(callback);

  latest.current = callback;
  useEffect(() => {
    const loop = { frame: 0 };
    const tick = (time: number) => {
      latest.current(time);
      loop.frame = requestAnimationFrame(tick);
    };

    loop.frame = requestAnimationFrame(tick);

    return () => cancelAnimationFrame(loop.frame);
  }, []);
};
