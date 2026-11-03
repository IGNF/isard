/**
 * The home screen, dark: isard named and told in a line, one example featured full width, then the examples by group,
 * each group a row of portrait cards scrolled sideways (its picture, its title over it)
 */
import { LinearGradient } from 'expo-linear-gradient';
import { Image, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { GROUPS, ISARD_VERSION } from './generated/examples';
import { THUMBS } from './generated/thumbs';
import { theme } from './theme';

/** The example featured at the top */
const FEATURED = {
  slug: 'vector-night',
  title: 'Paris la nuit',
  line: 'La carte vectorielle 3D, fenêtres et rues allumées',
};

/** The documentation's groups in French */
const GROUP_NAMES: Record<string, string> = {
  'Getting started': 'Pour commencer',
  Basemaps: 'Fonds de carte',
  'Relief and rasters': 'Relief et rasters',
  'Data layers': 'Couches de données',
  'Services and access': 'Services et accès',
  '3D city': 'La ville en 3D',
  '3D Tiles': '3D Tiles',
  'Point clouds': 'Nuages de points',
  'Models in the scene': 'Des modèles dans la scène',
  'Street level': 'Au niveau de la rue',
  'BIM and indoor': 'BIM et intérieur',
  Simulations: 'Simulations',
  'Measures and analyses': 'Mesures et analyses',
  'Comparing two states': 'Comparer deux états',
};

/** A card's picture, a dark gradient at its foot for its title */
const Picture = ({ slug, style }: { slug: string; style: object }) => {
  const thumb = THUMBS[slug];

  return (
    <View style={[styles.picture, style]}>
      {thumb !== undefined && <Image source={thumb} style={StyleSheet.absoluteFill} resizeMode="cover" />}
      <LinearGradient
        colors={['transparent', 'rgba(5,8,16,0.85)']}
        locations={[0.45, 1]}
        style={StyleSheet.absoluteFill}
      />
    </View>
  );
};

export const HomeScreen = ({ onOpen }: { onOpen: (slug: string, title: string) => void }) => {
  const insets = useSafeAreaInsets();
  const count = GROUPS.reduce((sum, g) => sum + g.examples.length, 0);

  return (
    <ScrollView
      style={styles.screen}
      contentContainerStyle={{ paddingTop: insets.top + 12, paddingBottom: insets.bottom + 32 }}
    >
      <View style={styles.head}>
        <Text style={styles.eyebrow}>IGN · cartographie web 2D/3D</Text>
        <Text style={styles.name}>isard</Text>
        <Text style={styles.intro}>
          Globe, relief, ville en 3D, 3D Tiles, nuages de points, BIM, vent : {count} exemples qui tournent sur ce
          téléphone comme dans un navigateur.
        </Text>
      </View>

      <Pressable
        onPress={() => onOpen(FEATURED.slug, FEATURED.title)}
        style={({ pressed }) => [styles.featured, pressed && styles.pressed]}
        accessibilityRole="button"
      >
        <Picture slug={FEATURED.slug} style={styles.featuredPicture} />
        <View style={styles.featuredText}>
          <Text style={styles.badge}>À LA UNE</Text>
          <Text style={styles.featuredTitle}>{FEATURED.title}</Text>
          <Text style={styles.featuredLine}>{FEATURED.line}</Text>
        </View>
      </Pressable>

      {GROUPS.map((group) => (
        <View key={group.title} style={styles.group}>
          <Text style={styles.groupTitle}>{GROUP_NAMES[group.title] ?? group.title}</Text>
          <ScrollView horizontal showsHorizontalScrollIndicator={false} contentContainerStyle={styles.row}>
            {group.examples.map(({ slug, title }) => (
              <Pressable
                key={slug}
                onPress={() => onOpen(slug, title)}
                style={({ pressed }) => [styles.card, pressed && styles.pressed]}
                accessibilityRole="button"
                accessibilityLabel={title}
              >
                <Picture slug={slug} style={StyleSheet.absoluteFill} />
                <Text style={styles.cardTitle} numberOfLines={2}>
                  {title}
                </Text>
              </Pressable>
            ))}
          </ScrollView>
        </View>
      ))}

      <Text style={styles.footer}>isard {ISARD_VERSION} · IGN · licence MIT</Text>
    </ScrollView>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: theme.background },
  head: { paddingHorizontal: 20, marginBottom: 18 },
  eyebrow: { color: theme.accent, fontSize: 13, fontWeight: '700', letterSpacing: 0.4, textTransform: 'uppercase' },
  name: { color: theme.text, fontSize: 48, fontWeight: '800', letterSpacing: -1.5, marginTop: 2 },
  intro: { color: theme.muted, fontSize: 16, lineHeight: 23, marginTop: 6 },
  featured: { marginHorizontal: 16, height: 380, borderRadius: 28, overflow: 'hidden', backgroundColor: theme.card },
  featuredPicture: { position: 'absolute', top: 0, right: 0, bottom: 0, left: 0 },
  featuredText: { position: 'absolute', left: 20, right: 20, bottom: 20 },
  badge: {
    alignSelf: 'flex-start',
    color: '#fff',
    fontSize: 11,
    fontWeight: '800',
    letterSpacing: 1,
    backgroundColor: theme.accent,
    paddingHorizontal: 8,
    paddingVertical: 4,
    borderRadius: 6,
    overflow: 'hidden',
    marginBottom: 10,
  },
  featuredTitle: { color: '#fff', fontSize: 30, fontWeight: '800', letterSpacing: -0.6 },
  featuredLine: { color: 'rgba(255,255,255,0.8)', fontSize: 15, marginTop: 4 },
  group: { marginTop: 28 },
  groupTitle: {
    color: theme.text,
    fontSize: 21,
    fontWeight: '700',
    letterSpacing: -0.3,
    paddingHorizontal: 20,
    marginBottom: 12,
  },
  row: { paddingHorizontal: 16, gap: 12 },
  card: { width: 158, height: 206, borderRadius: 20, overflow: 'hidden', backgroundColor: theme.card },
  picture: { backgroundColor: theme.card, overflow: 'hidden' },
  cardTitle: { position: 'absolute', left: 12, right: 12, bottom: 12, color: '#fff', fontSize: 15, fontWeight: '700' },
  pressed: { opacity: 0.85, transform: [{ scale: 0.98 }] },
  footer: { textAlign: 'center', color: theme.faint, fontSize: 12, marginTop: 36 },
});
