// Settings, «Джарвис»: the faces. Each looks around by itself and is glad when
// the pointer comes near, so there is nothing to press to see them alive.

import { useState } from "react";
import { JarvisFace } from "../island/skins/JarvisFace";
import { SKINS, type SkinId } from "../island/skins/types";

export function SkinGallery({ value, onChange }: { value: SkinId; onChange: (skin: SkinId) => void }) {
  const [near, setNear] = useState<SkinId | null>(null);

  const card = (s: (typeof SKINS)[number], scale: number) => (
    <button
      key={s.id}
      type="button"
      role="radio"
      aria-checked={value === s.id}
      className={`skin-card${value === s.id ? " is-on" : ""}`}
      onPointerEnter={() => setNear(s.id)}
      onPointerLeave={() => setNear((id) => (id === s.id ? null : id))}
      onClick={() => onChange(s.id)}
    >
      <span className="skin-stage" aria-hidden="true">
        <JarvisFace skin={s.id} mood={near === s.id ? "happy" : "attentive"} scale={scale} />
      </span>
      <span className="skin-meta">
        <span className="skin-name">{s.label}</span>
        <span className="skin-desc">{s.desc}</span>
      </span>
    </button>
  );

  return (
    <div className="skin-gallery">
      <div className="skin-grid" role="radiogroup" aria-label="Облик Джарвиса">
        {SKINS.map((s) => card(s, 2.7))}
      </div>
    </div>
  );
}
