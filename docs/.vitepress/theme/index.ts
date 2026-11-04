import DefaultTheme from 'vitepress/theme';
import { h } from 'vue';
import ArchitectureDiagram from './ArchitectureDiagram.vue';
import ExampleCalls from './ExampleCalls.vue';
import HomeAtlas from './HomeAtlas.vue';
import HomeGlobe from './HomeGlobe.vue';
import HomeStacks from './HomeStacks.vue';
import LiveExample from './LiveExample.vue';
import PhoneExample from './PhoneExample.vue';
import './style.css';

export default {
  extends: DefaultTheme,
  // The live globe between the home page's hero and its features
  Layout: () => h(DefaultTheme.Layout, null, { 'home-hero-after': () => h(HomeGlobe) }),
  enhanceApp({ app }) {
    app.component('ArchitectureDiagram', ArchitectureDiagram);
    app.component('ExampleCalls', ExampleCalls);
    app.component('HomeAtlas', HomeAtlas);
    app.component('HomeStacks', HomeStacks);
    app.component('LiveExample', LiveExample);
    app.component('PhoneExample', PhoneExample);
  },
};
