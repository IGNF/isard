/** An example full screen: its page in a WebView to the edges of the screen, a round button floating over it to go
 * back; the data files the page asks for read from the app's assets and sent to it */
import { Asset } from 'expo-asset';
import { File } from 'expo-file-system';
import { LinearGradient } from 'expo-linear-gradient';
import { useMemo, useRef, useState } from 'react';
import { ActivityIndicator, Pressable, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { WebView, type WebViewMessageEvent } from 'react-native-webview';
import { FILES } from './generated/files';
import { exampleHtml, LIGHT_OPTIONS, PAGE_BASE } from './page';

/** The WebView without extra props: `WebViewProps & undefined` is `never` under strict null checks (react-native-webview
 * 14's types), as `isard-react-native` notes */
type NoProps = Record<never, never>;

/** A data file's bytes as base64, from the app's assets */
const readFile = async (name: string): Promise<string> => {
  const module = FILES[name];

  if (module === undefined) throw new Error(`no file ${name} in the app`);

  const asset = Asset.fromModule(module);

  await asset.downloadAsync();

  return new File(asset.localUri ?? asset.uri).base64();
};

export const ExampleScreen = ({ slug, title, onBack }: { slug: string; title: string; onBack: () => void }) => {
  const view = useRef<WebView<NoProps>>(null);
  const insets = useSafeAreaInsets();
  const [loading, setLoading] = useState(true);
  // How many times iOS closed the page's process (its memory): once, the page loaded again lighter; twice, said rather
  // than a blank screen or the page loaded again to be closed again
  const [closed, setClosed] = useState(0);
  const light = closed > 0;
  const source = useMemo(
    () => ({ html: light ? exampleHtml(slug, LIGHT_OPTIONS) : exampleHtml(slug), baseUrl: PAGE_BASE }),
    [slug, light],
  );

  const onClosed = () => {
    setLoading(true);
    setClosed((times) => times + 1);
  };

  /** What the page asks for: a data file, sent back by `__isardReceive`; its errors in the console */
  const onMessage = async ({ nativeEvent }: WebViewMessageEvent) => {
    const message: unknown = JSON.parse(nativeEvent.data);

    if (typeof message !== 'object' || message === null || !('type' in message)) return;
    if (message.type === 'error' && 'message' in message) console.warn(`${slug}: ${String(message.message)}`);
    if (message.type !== 'file' || !('name' in message) || typeof message.name !== 'string') return;

    const name = message.name;
    const reply = await readFile(name).then(
      (base64) => `window.__isardReceive(${JSON.stringify(name)}, ${JSON.stringify(base64)}); true;`,
      (error: unknown) => `window.__isardReceive(${JSON.stringify(name)}, '', ${JSON.stringify(String(error))}); true;`,
    );

    view.current?.injectJavaScript(reply);
  };

  return (
    <View style={styles.screen}>
      <WebView<NoProps>
        ref={view}
        source={source}
        originWhitelist={['*']}
        onMessage={onMessage}
        onLoadEnd={() => setLoading(false)}
        onContentProcessDidTerminate={onClosed}
        allowsInlineMediaPlayback
        mediaPlaybackRequiresUserAction={false}
        contentInsetAdjustmentBehavior="never"
        bounces={false}
        webviewDebuggingEnabled
        style={styles.web}
      />
      {/* The status bar readable over a light map */}
      <LinearGradient
        colors={['rgba(7,10,18,0.55)', 'rgba(7,10,18,0)']}
        style={[styles.scrim, { height: insets.top + 36 }]}
        pointerEvents="none"
      />
      {loading && <ActivityIndicator style={StyleSheet.absoluteFill} color="#4d8dff" size="large" />}
      {closed > 1 && (
        <View style={styles.closed}>
          <Text style={styles.closedTitle}>Trop lourd pour ce téléphone</Text>
          <Text style={styles.closedText}>
            iOS a fermé la page : elle demandait plus de mémoire qu'il n'en laisse à une page web.
          </Text>
        </View>
      )}
      <Pressable
        onPress={onBack}
        hitSlop={10}
        accessibilityRole="button"
        accessibilityLabel={`Retour, ${title}`}
        style={({ pressed }) => [styles.back, { top: insets.top + 8 }, pressed && styles.pressed]}
      >
        <Text style={styles.backIcon}>‹</Text>
      </Pressable>
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: '#070a12' },
  web: { flex: 1, backgroundColor: '#070a12' },
  scrim: { position: 'absolute', top: 0, left: 0, right: 0 },
  back: {
    position: 'absolute',
    left: 14,
    width: 42,
    height: 42,
    borderRadius: 21,
    alignItems: 'center',
    justifyContent: 'center',
    backgroundColor: 'rgba(255,255,255,0.88)',
    shadowColor: '#000',
    shadowOpacity: 0.3,
    shadowRadius: 10,
    shadowOffset: { width: 0, height: 4 },
    elevation: 6,
  },
  backIcon: { color: '#101828', fontSize: 30, lineHeight: 32, marginTop: -3, marginLeft: -2, fontWeight: '500' },
  pressed: { opacity: 0.7 },
  closed: {
    ...StyleSheet.absoluteFill,
    alignItems: 'center',
    justifyContent: 'center',
    padding: 32,
    gap: 10,
    backgroundColor: '#070a12',
  },
  closedTitle: { color: '#f4f6fb', fontSize: 20, fontWeight: '700', textAlign: 'center' },
  closedText: { color: '#9aa3b5', fontSize: 15, lineHeight: 21, textAlign: 'center' },
});
