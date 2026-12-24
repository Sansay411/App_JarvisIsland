// Building blocks shared by the settings sections.

import { motion } from "motion/react";
import { type ReactNode, useEffect, useState } from "react";

export function Row({
  label,
  hint,
  children,
  wide,
}: {
  label: ReactNode;
  hint?: ReactNode;
  children: ReactNode;
  wide?: boolean;
}) {
  return (
    <div className={`row${wide ? " is-wide" : ""}`}>
      <div className="row-text">
        <div className="row-label">{label}</div>
        {hint && <div className="row-hint">{hint}</div>}
      </div>
      <div className="row-control">{children}</div>
    </div>
  );
}

function sameList(a: string[], b: string[]): boolean {
  return a.length === b.length && a.every((v, i) => v === b[i]);
}

function parseListText(raw: string, separator: "\n" | ","): string[] {
  return raw
    .split(separator)
    .map((s) => s.trim())
    .filter(Boolean);
}

/** Multi-item textarea that preserves trailing spaces, commas and newlines while typing. */
export function ListTextarea({
  values,
  separator,
  rows = 3,
  className,
  placeholder,
  spellCheck = false,
  onChange,
}: {
  values: string[];
  separator: "\n" | ",";
  rows?: number;
  className?: string;
  placeholder?: string;
  spellCheck?: boolean;
  onChange: (next: string[]) => void;
}) {
  const joiner = separator === "," ? ", " : "\n";
  const [raw, setRaw] = useState(() => values.join(joiner));

  // biome-ignore lint/correctness/useExhaustiveDependencies: intentional dependency list for effect/memo timing
  useEffect(() => {
    const parsed = parseListText(raw, separator);
    if (!sameList(parsed, values)) {
      setRaw(values.join(joiner));
    }
  }, [values, separator, joiner]);

  return (
    <textarea
      className={className}
      rows={rows}
      value={raw}
      placeholder={placeholder}
      spellCheck={spellCheck}
      onChange={(e) => {
        const nextRaw = e.target.value;
        setRaw(nextRaw);
        const parsed = parseListText(nextRaw, separator);
        if (!sameList(parsed, values)) {
          onChange(parsed);
        }
      }}
      onBlur={() => {
        const parsed = parseListText(raw, separator);
        onChange(parsed);
        setRaw(parsed.join(joiner));
      }}
    />
  );
}

/** Number input that allows free typing/backspacing and clamps on blur. */
export function ClampedNumberInput({
  value,
  min,
  max,
  fallback,
  className = "narrow",
  onChange,
}: {
  value: number;
  min: number;
  max: number;
  fallback?: number;
  className?: string;
  onChange: (next: number) => void;
}) {
  const [raw, setRaw] = useState(() => String(value));

  // biome-ignore lint/correctness/useExhaustiveDependencies: intentional dependency list for effect/memo timing
  useEffect(() => {
    const parsed = Math.round(Number(raw));
    if (raw.trim() === "" || !Number.isFinite(parsed) || Math.max(min, Math.min(max, parsed)) !== value) {
      setRaw(String(value));
    }
  }, [value, min, max]);

  const commit = (text: string) => {
    const n = Math.round(Number(text));
    const clamped = text.trim() !== "" && Number.isFinite(n) ? Math.max(min, Math.min(max, n)) : (fallback ?? min);
    setRaw(String(clamped));
    if (clamped !== value) onChange(clamped);
  };

  return (
    <input
      className={className}
      type="number"
      min={min}
      max={max}
      value={raw}
      onChange={(e) => {
        const text = e.target.value;
        setRaw(text);
        const n = Math.round(Number(text));
        if (text.trim() !== "" && Number.isFinite(n) && n >= min && n <= max) {
          onChange(n);
        }
      }}
      onBlur={() => commit(raw)}
    />
  );
}

/** Time input with an optional inline clear button when clearing disables the schedule. */
export function ClearableTimeInput({
  value,
  ariaLabel,
  onChange,
}: {
  value: string;
  ariaLabel?: string;
  onChange: (next: string) => void;
}) {
  return (
    <span className="inline" style={{ width: "auto" }}>
      <input type="time" value={value} aria-label={ariaLabel} onChange={(e) => onChange(e.target.value)} />
      {value && (
        <button
          type="button"
          className="btn"
          style={{ padding: "5px 9px", fontSize: "12px" }}
          title="Очистить время"
          aria-label="Очистить время"
          onClick={() => onChange("")}
        >
          ×
        </button>
      )}
    </span>
  );
}

export function Group({ title, children }: { title?: string; children: ReactNode }) {
  return (
    <div className="group">
      {title && <h2>{title}</h2>}
      <div className="group-rows">{children}</div>
    </div>
  );
}

export function Switch({
  checked,
  onChange,
  label,
}: {
  checked: boolean;
  onChange: (v: boolean) => void;
  label: string;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      className={`switch${checked ? " is-on" : ""}`}
      onClick={() => onChange(!checked)}
    >
      <span />
    </button>
  );
}

export function Segmented<T extends string>({
  value,
  options,
  onChange,
  label,
}: {
  value: T;
  options: { id: T; label: string }[];
  onChange: (v: T) => void;
  label: string;
}) {
  return (
    <div className="segmented" role="radiogroup" aria-label={label}>
      {options.map((o) => (
        // biome-ignore lint/a11y/useSemanticElements: custom-styled widget preserving existing DOM and CSS layout
        <button
          type="button"
          key={o.id}
          role="radio"
          aria-checked={value === o.id}
          className={value === o.id ? "is-on" : ""}
          onClick={() => onChange(o.id)}
        >
          {value === o.id && (
            <motion.span
              layoutId={`seg-${label}`}
              className="segmented-thumb"
              transition={{ type: "spring", stiffness: 500, damping: 38 }}
            />
          )}
          <span className="segmented-text">{o.label}</span>
        </button>
      ))}
    </div>
  );
}
