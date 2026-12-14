// The window measures text with the library Pretext (vendor/pretext, a copy of version 1.0.0).
// This file is a module, because the library is one; the script of the screens is not. It gives
// the script the functions that it uses and tells it that they are there.
import { clearCache, measureLineStats, measureNaturalWidth, prepare } from "./vendor/pretext/layout.js";

window.pretext = { clearCache, measureLineStats, measureNaturalWidth, prepare };
window.dispatchEvent(new Event("pretext-ready"));
