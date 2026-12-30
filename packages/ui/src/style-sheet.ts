/**
 * Styles of the widgets (markers, popups, panels, the controls of `isard/ui`), added to the page as the first of them is
 * placed, after the map's own (`addStyle`). Colors are custom properties, as the map's.
 */

import { addStyle, type GeoMap } from 'isard';

const CSS = `
:where(:root) {
  --isard-popup-bg: #fff;
  --isard-popup-fg: #1d2433;
  --isard-marker-color: #3a6fd8;
}
.isard-ctrl-compass svg { transition: transform 0.05s; }
.isard-ctrl-time { display: flex; align-items: center; gap: 6px; padding: 0 8px 0 0; font: 12px/1.4 system-ui, sans-serif; color: var(--isard-ctrl-fg); }
.isard-ctrl-time button { width: 29px; height: 29px; border-radius: 4px 0 0 4px; }
.isard-ctrl-time input { width: min(160px, 30vw); accent-color: var(--isard-ctrl-active); }
.isard-ctrl-time-label { white-space: nowrap; font-variant-numeric: tabular-nums; }
.isard-ctrl-scale {
  box-sizing: border-box; padding: 0 5px; border: 2px solid var(--isard-ctrl-fg); border-top: 0;
  background: var(--isard-attrib-bg); color: var(--isard-ctrl-fg); font: 11px/1.4 system-ui, sans-serif; white-space: nowrap;
}
.isard-ctrl-coordinates {
  padding: 2px 6px; border: 0; border-radius: 4px; cursor: copy; background: var(--isard-attrib-bg);
  color: var(--isard-ctrl-fg); font: 11px/1.4 system-ui, sans-serif; font-variant-numeric: tabular-nums; white-space: pre;
}
.isard-ctrl-coordinates:focus-visible { outline: 2px solid var(--isard-focus); }
.isard-ctrl-search { position: relative; width: 260px; }
.isard-ctrl-search input {
  box-sizing: border-box; width: 100%; padding: 6px 10px; border: 0; border-radius: 4px; outline: none;
  background: var(--isard-ctrl-bg); color: var(--isard-ctrl-fg); box-shadow: var(--isard-ctrl-shadow); font: 13px system-ui, sans-serif;
}
.isard-ctrl-search input:focus-visible { box-shadow: 0 0 0 2px var(--isard-focus); }
.isard-ctrl-search ul {
  position: absolute; left: 0; right: 0; margin: 4px 0 0; padding: 4px 0; list-style: none; border-radius: 4px;
  background: var(--isard-ctrl-bg); color: var(--isard-ctrl-fg); box-shadow: var(--isard-ctrl-shadow); font: 13px system-ui, sans-serif;
}
.isard-ctrl-search li { padding: 5px 10px; cursor: pointer; }
.isard-ctrl-search li:hover, .isard-ctrl-search li[aria-selected="true"] { background: var(--isard-ctrl-hover); }
.isard-ctrl-minimap { overflow: hidden; cursor: pointer; border-radius: 4px; box-shadow: var(--isard-ctrl-shadow); background: var(--isard-ctrl-bg); }
.isard-marker { position: absolute; top: 0; left: 0; pointer-events: auto; will-change: transform; }
.isard-marker-draggable { cursor: grab; touch-action: none; }
.isard-marker-dragging { cursor: grabbing; }
.isard-marker-stem { position: absolute; z-index: -1; width: 2px; margin-left: -1px; transform-origin: top center; background: var(--isard-marker-color); opacity: 0.8; pointer-events: none; }
.isard-marker-stem::after { content: ""; position: absolute; bottom: -3px; left: -2px; width: 6px; height: 6px; border-radius: 50%; background: inherit; }
.isard-marker-pin { display: block; color: var(--isard-marker-color); filter: drop-shadow(0 1px 2px rgb(0 0 0 / 0.35)); }
.isard-panel { position: absolute; top: 0; left: 0; transform-origin: 0 0; pointer-events: auto; will-change: transform; }
.isard-popup {
  position: absolute; top: 0; left: 0; display: flex; pointer-events: none; will-change: transform; z-index: 1;
  color: var(--isard-popup-fg);
}
.isard-popup-anchor-top, .isard-popup-anchor-top-left, .isard-popup-anchor-top-right { flex-direction: column; }
.isard-popup-anchor-bottom, .isard-popup-anchor-bottom-left, .isard-popup-anchor-bottom-right {
  flex-direction: column-reverse;
}
.isard-popup-anchor-left { flex-direction: row; }
.isard-popup-anchor-right { flex-direction: row-reverse; }
.isard-popup-tip { width: 0; height: 0; border: 10px solid transparent; z-index: 1; }
.isard-popup-anchor-top .isard-popup-tip { align-self: center; border-top: none; border-bottom-color: var(--isard-popup-bg); }
.isard-popup-anchor-top-left .isard-popup-tip {
  align-self: flex-start; border-top: none; border-left: none; border-bottom-color: var(--isard-popup-bg);
}
.isard-popup-anchor-top-right .isard-popup-tip {
  align-self: flex-end; border-top: none; border-right: none; border-bottom-color: var(--isard-popup-bg);
}
.isard-popup-anchor-bottom .isard-popup-tip { align-self: center; border-bottom: none; border-top-color: var(--isard-popup-bg); }
.isard-popup-anchor-bottom-left .isard-popup-tip {
  align-self: flex-start; border-bottom: none; border-left: none; border-top-color: var(--isard-popup-bg);
}
.isard-popup-anchor-bottom-right .isard-popup-tip {
  align-self: flex-end; border-bottom: none; border-right: none; border-top-color: var(--isard-popup-bg);
}
.isard-popup-anchor-left .isard-popup-tip { align-self: center; border-left: none; border-right-color: var(--isard-popup-bg); }
.isard-popup-anchor-right .isard-popup-tip { align-self: center; border-right: none; border-left-color: var(--isard-popup-bg); }
.isard-popup-content {
  position: relative; padding: 12px 14px; border-radius: 4px; background: var(--isard-popup-bg);
  box-shadow: 0 1px 4px rgb(0 0 0 / 0.2); pointer-events: auto; overflow-wrap: break-word;
}
.isard-popup-has-close .isard-popup-content { padding-right: 26px; }
.isard-popup-anchor-top-left .isard-popup-content { border-top-left-radius: 0; }
.isard-popup-anchor-top-right .isard-popup-content { border-top-right-radius: 0; }
.isard-popup-anchor-bottom-left .isard-popup-content { border-bottom-left-radius: 0; }
.isard-popup-anchor-bottom-right .isard-popup-content { border-bottom-right-radius: 0; }
.isard-popup-close {
  position: absolute; top: 0; right: 0; width: 22px; height: 22px; padding: 0; border: 0; border-radius: 0 4px 0 4px;
  background: transparent; color: inherit; font: 18px/22px system-ui, sans-serif; cursor: pointer;
}
.isard-popup-close:hover { background: rgb(0 0 0 / 0.05); }
.isard-popup-close:focus-visible {
  outline: 2px solid var(--isard-focus); outline-offset: -2px;
}
`;

/** Adds the widgets' styles to the page of `map`, once */
export const styleWidgets = (map: GeoMap): void => addStyle(map.getContainer().ownerDocument, 'widgets', CSS);
