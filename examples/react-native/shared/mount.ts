/** The examples' entry: their app registered, run in the page on the web */
import type { ComponentType } from 'react';
import { AppRegistry, type RootTag } from 'react-native';

/**
 * Registers an example's app under `name`: in a React Native app, `index.js` runs it; on the web, React Native for Web
 * runs it here, in the page's #root (an element, where React Native's types know only a native view's tag)
 */
export const mount = (name: string, App: ComponentType): void => {
  AppRegistry.registerComponent(name, () => App);

  const root = document.getElementById('root');

  if (root) AppRegistry.runApplication(name, { rootTag: root as unknown as RootTag, initialProps: {} });
};
