/**
 * The map in a React Native app: a WebView holding isard's page (`html.ts`), driven by the props and the ref
 * (`bridge.ts`). The page's origin is the CDN's (`baseUrl`): its workers start as they do on the web.
 */
import { forwardRef, useMemo, useRef } from 'react';
import type { StyleProp, ViewStyle } from 'react-native';
import { WebView } from 'react-native-webview';
import { type IsardMapViewHandle, type MapViewProps, useMapBridge } from './bridge.ts';
import { DEFAULT_ISARD_URL, mapHtml } from './html.ts';

/** The WebView without extra props: its type parameter defaults to `undefined`, and `WebViewProps & undefined` is
 * `never` under strict null checks (react-native-webview 14's types) */
type NoProps = Record<never, never>;

/** The scheme and host of a URL (React Native's `URL` has no `origin`) */
const originOf = (url: string): string => /^[a-z][a-z0-9+.-]*:\/\/[^/]+/i.exec(url)?.[0] ?? 'about:blank';

export interface IsardMapViewProps extends MapViewProps {
  style?: StyleProp<ViewStyle>;
}

export const IsardMapView = forwardRef<IsardMapViewHandle, IsardMapViewProps>(
  ({ style, isardUrl = DEFAULT_ISARD_URL, ...props }, ref) => {
    const webview = useRef<WebView<NoProps>>(null);
    const bridge = useMapBridge(props, ref, (text) => webview.current?.postMessage(text));
    const source = useMemo(() => ({ html: mapHtml(isardUrl), baseUrl: `${originOf(isardUrl)}/` }), [isardUrl]);

    return (
      <WebView<NoProps>
        ref={webview}
        style={style}
        source={source}
        originWhitelist={['*']}
        javaScriptEnabled
        onMessage={(event) => bridge.receive(event.nativeEvent.data)}
        // iOS closed the page's process (memory): loaded again, the map made again from the props
        onContentProcessDidTerminate={() => webview.current?.reload()}
        // The map takes the gestures, not the page
        bounces={false}
        scrollEnabled={false}
        overScrollMode="never"
      />
    );
  },
);

IsardMapView.displayName = 'IsardMapView';
