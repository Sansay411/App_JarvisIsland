// The sky behind the settings: still, like in a window. It does not move, does
// not follow the pointer and does not scroll with the page. Colours for both
// themes are in `sky.css`.

import "./sky.css";

export function SkyStill() {
  return <div className="sky-still" aria-hidden="true" />;
}
