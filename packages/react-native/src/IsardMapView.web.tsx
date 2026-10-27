/**
 * The map of `IsardMapView` on the web (React Native for Web, or a page of the documentation): the same page and
 * messages as in the app's WebView, in an iframe. What runs in a browser runs as in the app, the bridge included.
 */
import { type CSSProperties, forwardRef, useEffect, useMemo, useRef } from 'react';
import { type IsardMapViewHandle, type MapViewProps, useMapBridge } from './bridge.ts';
import { DEFAULT_ISARD_URL, mapHtml } from './html.ts';

export interface IsardMapViewProps extends MapViewProps {
  style?: CSSProperties;
}

export const IsardMapView = forwardRef<IsardMapViewHandle, IsardMapViewProps>(
  ({ style, isardUrl = DEFAULT_ISARD_URL, ...props }, ref) => {
    const frame = useRef<HTMLIFrameElement>(null);
    const bridge = useMapBridge(props, ref, (text) => frame.current?.contentWindow?.postMessage(text, '*'));
    const html = useMemo(() => mapHtml(isardUrl), [isardUrl]);

    // Passes the page's messages to the bridge while the view is there (only those of its own iframe); the listener
    // is removed with the view
    useEffect(() => {
      const receive = (event: MessageEvent) => {
        if (event.source === frame.current?.contentWindow) bridge.receive(event.data);
      };

      window.addEventListener('message', receive);

      return () => window.removeEventListener('message', receive);
    }, [bridge]);

    return (
      <iframe
        ref={frame}
        title="Map"
        srcDoc={html}
        style={{ border: 0, display: 'block', width: '100%', height: '100%', ...style }}
      />
    );
  },
);

IsardMapView.displayName = 'IsardMapView';
