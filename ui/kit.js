// One import that registers every tag of the kit.
import { EventPicker } from './components/event-picker.js';

export { get, send, watch, setFake } from './core/http.js';
export { icon, iconNames } from './core/icons.js';

/** Every element and component, for the docs and the gallery. */
export const all = [EventPicker];
