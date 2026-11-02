/**
 * Private sources in a React Native app: a private stream of the Géoplateforme read with an account typed in React
 * Native fields. Once signed in, its `Authorization` header goes with every request isard makes in the page to the
 * private streams (`setRequestHeaders`, called in the page), and the communes of the Métropole Nice Côte d'Azur come as
 * vector tiles, colored by their forest; signed out, the header stops and the communes go.
 */
import { IsardMapView, type IsardMapViewHandle, type IsardObject } from 'isard-react-native';
import { useRef, useState } from 'react';
import { AppRegistry, Pressable, type RootTag, StyleSheet, Text, TextInput, View } from 'react-native';
import { basic, CENTER, COMMUNES_STYLE, PRIVATE, refused } from '../../shared/private-sources.ts';

const OPTIONS = { center: CENTER, zoom: 9.5, basemap: 'ign-plan-grey' };

const App = () => {
  const page = useRef<{ view: IsardMapViewHandle; tiles?: IsardObject }>(undefined);
  const [login, setLogin] = useState('');
  const [password, setPassword] = useState('');
  const [signedIn, setSignedIn] = useState(false);
  const [status, setStatus] = useState('');

  const ready = (view: IsardMapViewHandle) => {
    page.current = { view };
  };

  const signIn = async () => {
    const view = page.current?.view;

    if (!view) return;

    const authorization = basic(login, password);

    setStatus('Signing in…');

    const why = await refused(authorization);

    if (why) {
      setStatus(why);

      return;
    }
    view.module('isard').setRequestHeaders(PRIVATE, { Authorization: authorization });

    const tiles = view.api.vectorTiles({
      style: COMMUNES_STYLE,
      attribution: 'Métropole Nice Côte d’Azur, IGN (beta)',
    });

    tiles.raster();
    page.current = { view, tiles };
    setSignedIn(true);
    setStatus('Signed in: the communes, colored by their forest.');
  };

  const signOut = () => {
    const view = page.current?.view;

    if (!view) return;
    view.module('isard').setRequestHeaders(PRIVATE);
    page.current?.tiles?.remove();
    page.current = { view };
    setSignedIn(false);
    setStatus('');
  };

  const press = () => {
    if (signedIn) signOut();
    else signIn().catch((error: unknown) => setStatus(String(error)));
  };

  return (
    <View style={styles.screen}>
      <IsardMapView style={styles.map} options={OPTIONS} onReady={ready} />
      <View style={styles.sheet}>
        <Text style={styles.title}>Private sources</Text>
        {signedIn ? null : (
          <>
            <TextInput
              style={styles.input}
              value={login}
              placeholder="Login"
              autoCapitalize="none"
              autoCorrect={false}
              autoComplete="username"
              onChangeText={setLogin}
            />
            <TextInput
              style={styles.input}
              value={password}
              placeholder="Password"
              secureTextEntry
              autoComplete="current-password"
              onChangeText={setPassword}
            />
          </>
        )}
        <Pressable style={styles.button} onPress={press}>
          <Text style={styles.buttonText}>{signedIn ? 'Sign out' : 'Sign in'}</Text>
        </Pressable>
        {status ? <Text style={styles.note}>{status}</Text> : null}
      </View>
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
  sheet: {
    position: 'absolute',
    left: 12,
    right: 12,
    bottom: 12,
    padding: 14,
    borderRadius: 14,
    backgroundColor: 'rgba(255, 255, 255, 0.94)',
  },
  title: { fontSize: 15, fontWeight: '600', color: '#1d2433' },
  input: {
    marginTop: 8,
    paddingVertical: 6,
    paddingHorizontal: 8,
    borderRadius: 8,
    borderWidth: 1,
    borderColor: '#ccd1da',
    fontSize: 14,
  },
  button: {
    marginTop: 8,
    alignSelf: 'flex-start',
    paddingVertical: 6,
    paddingHorizontal: 12,
    borderRadius: 8,
    backgroundColor: '#1d2433',
  },
  buttonText: { color: '#ffffff', fontSize: 14 },
  note: { color: '#5b6372', fontSize: 12, marginTop: 8 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('PrivateSources', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('PrivateSources', { rootTag: root as unknown as RootTag, initialProps: {} });
