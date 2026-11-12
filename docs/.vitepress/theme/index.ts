import DefaultTheme from 'vitepress/theme';
import { h } from 'vue';
import ArchitectureDiagram from './ArchitectureDiagram.vue';
import ExampleCalls from './ExampleCalls.vue';
import ExampleGallery from './ExampleGallery.vue';
import ExampleRelated from './ExampleRelated.vue';
import HomeAtlas from './HomeAtlas.vue';
import HomeGlobe from './HomeGlobe.vue';
import HomeStacks from './HomeStacks.vue';
import LiveExample from './LiveExample.vue';
import { keepLanguage } from './languages.ts';
import PhoneExample from './PhoneExample.vue';
import SandboxPage from './SandboxPage.vue';
import './style.css';

export default {
  extends: DefaultTheme,
  // The live globe between the home page's hero and its features; under an example's page, where to go next
  Layout: () =>
    h(DefaultTheme.Layout, null, {
      'home-hero-after': () => h(HomeGlobe),
      'doc-footer-before': () => h(ExampleRelated),
    }),
  enhanceApp({ app, router }) {
    app.component('ArchitectureDiagram', ArchitectureDiagram);
    app.component('ExampleCalls', ExampleCalls);
    app.component('ExampleGallery', ExampleGallery);
    app.component('HomeAtlas', HomeAtlas);
    app.component('HomeStacks', HomeStacks);
    app.component('LiveExample', LiveExample);
    app.component('PhoneExample', PhoneExample);
    app.component('SandboxPage', SandboxPage);
    if (typeof window !== 'undefined') keepLanguage(router);
  },
};
