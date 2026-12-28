// Single entry point rendering JARVIS's face in whichever skin is active
// (either passed explicitly via `skin` or read from `usePrefs`). The running
// tool's activity is held a moment so quick calls don't flicker.

import { usePrefs } from "../../store/prefs";
import { AmberSkin } from "./AmberSkin";
import { EclipseSkin } from "./EclipseSkin";
import { MercurySkin } from "./MercurySkin";
import { MochiSkin } from "./MochiSkin";
import { PixelSkin } from "./PixelSkin";
import { PlasmaSkin } from "./PlasmaSkin";
import { SilkSkin } from "./SilkSkin";
import { SynapseSkin } from "./SynapseSkin";
import { type EyesProps, normalizeSkin } from "./types";
import { useSteadyActivity } from "./useSteadyActivity";

export function JarvisFace(input: EyesProps) {
  const prefSkin = usePrefs((s) => s.skin);
  const skin = input.skin ? normalizeSkin(input.skin) : prefSkin;
  const activity = useSteadyActivity(input.activity);
  const props: EyesProps = { ...input, activity };
  switch (skin) {
    case "pixel":
      return <PixelSkin {...props} />;
    case "silk":
      return <SilkSkin {...props} />;
    case "mochi":
      return <MochiSkin {...props} />;
    case "synapse":
      return <SynapseSkin {...props} />;
    case "eclipse":
      return <EclipseSkin {...props} />;
    case "mercury":
      return <MercurySkin {...props} />;
    case "plasma":
      return <PlasmaSkin {...props} />;
    case "amber":
    default:
      return <AmberSkin {...props} />;
  }
}
