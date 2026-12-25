/** Whether the page is on a touch screen (a phone, a tablet: its pointer coarse) */
export const touchScreen = (): boolean => typeof matchMedia === 'function' && matchMedia('(pointer: coarse)').matches;
