// Choices as blocks: a logo or an icon, a name, a line about it. One block of
// the set is chosen, the arrows move between them like in any radio group.

import type { ReactNode } from "react";
import { Icon } from "../ui/Icon";
import { RadioGroup, RadioItem } from "../ui/RadioGroup";

export interface Block<T extends string> {
  id: T;
  name: string;
  about?: ReactNode;
  mark?: ReactNode;
}

export function Blocks<T extends string>({
  label,
  value,
  blocks,
  onChange,
  columns = 3,
  list = false,
}: {
  label: string;
  value: T | null;
  blocks: readonly Block<T>[];
  onChange: (id: T) => void;
  columns?: 2 | 3;
  /** Lines one under another in place of tiles. */
  list?: boolean;
}) {
  const ids = blocks.map((b) => b.id);
  return (
    <RadioGroup
      className={list ? "blocks is-list" : `blocks is-${columns}`}
      value={value !== null && ids.includes(value) ? value : null}
      options={ids}
      onChange={onChange}
      label={label}
    >
      {blocks.map((b) => (
        <RadioItem key={b.id} value={b.id} className={`block${b.id === value ? " is-on" : ""}`}>
          {b.mark && <span className="block-mark">{b.mark}</span>}
          <span className="block-words">
            <span className="block-name">{b.name}</span>
            {b.about && <span className="block-about">{b.about}</span>}
          </span>
          <span className="block-tick" aria-hidden="true">
            <Icon name="check" size={12} />
          </span>
        </RadioItem>
      ))}
    </RadioGroup>
  );
}

/** The theme shown, not named: a small window in its colours. */
export function ThemePicture({ theme }: { theme: "system" | "light" | "dark" }) {
  const half = (kind: "light" | "dark") => (
    <span className={`theme-half is-${kind}`}>
      <i />
      <b />
      <b />
    </span>
  );
  return (
    <span className="theme-picture" aria-hidden="true">
      {theme !== "dark" && half("light")}
      {theme !== "light" && half("dark")}
    </span>
  );
}
