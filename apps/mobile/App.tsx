/** isard's examples on a phone: the home screen and its examples, one at a time; Android's back button goes home. A
 * link ending in `/example/<slug>` (`exp://…/--/example/vector-3d`) opens that example */
import { StatusBar } from 'expo-status-bar';
import { useEffect, useState } from 'react';
import { BackHandler, Linking } from 'react-native';
import { SafeAreaProvider } from 'react-native-safe-area-context';
import { ExampleScreen } from './src/ExampleScreen';
import { GROUPS } from './src/generated/examples';
import { HomeScreen } from './src/HomeScreen';

export default function App() {
  const [open, setOpen] = useState<{ slug: string; title: string }>();

  // A link to an example: the one the app was opened with, then those it receives
  useEffect(() => {
    const follow = (url: string | null | undefined) => {
      const slug = url?.match(/\/example\/([a-z0-9-]+)/)?.[1];
      const found = GROUPS.flatMap((g) => g.examples).find((e) => e.slug === slug);

      if (found) setOpen(found);
    };
    const subscription = Linking.addEventListener('url', ({ url }) => follow(url));

    Linking.getInitialURL().then(follow, () => undefined);

    return () => subscription.remove();
  }, []);

  // Back from an example to the home screen
  useEffect(() => {
    const subscription = BackHandler.addEventListener('hardwareBackPress', () => {
      if (!open) return false;
      setOpen(undefined);

      return true;
    });

    return () => subscription.remove();
  }, [open]);

  return (
    <SafeAreaProvider>
      <StatusBar style="light" />
      {open ? (
        <ExampleScreen slug={open.slug} title={open.title} onBack={() => setOpen(undefined)} />
      ) : (
        <HomeScreen onOpen={(slug, title) => setOpen({ slug, title })} />
      )}
    </SafeAreaProvider>
  );
}
