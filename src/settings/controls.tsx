// Building blocks shared by the settings sections.

import { motion } from "motion/react";
import { type ReactNode, useEffect, useId, useRef, useState } from "react";
import { RadioGroup, RadioItem } from "../ui/RadioGroup";
import type { SaveMode } from "./autoSave";

export interface RowIds {
  /** ID for a single native form control paired with `<label htmlFor={id}>`. */
  id: string;
  /** ID of the `.row-label` element (for `aria-labelledby` on multi-control groups). */
  labelId: string;
  /** ID of the `.row-hint` element when `hint` is rendered (for `aria-describedby`). */
  hintId?: string;
}

export function Row({
  label,
  hint,
  children,
  wide,
  htmlFor,
  group,
  mark,
}: {
  label: ReactNode;
  hint?: ReactNode;
  children: ReactNode | ((ids: RowIds) => ReactNode);
  wide?: boolean;
  htmlFor?: string;
  group?: boolean;
  /** A logo before the words. */
  mark?: ReactNode;
}) {
  const baseId = useId();
  const controlId = htmlFor ?? `${baseId}-control`;
  const labelId = `${baseId}-label`;
  const hintId = hint ? `${baseId}-hint` : undefined;
  const isSingleControl = !group && (Boolean(htmlFor) || typeof children === "function");
  const content = typeof children === "function" ? children({ id: controlId, labelId, hintId }) : children;
  const hasControl = content !== null && content !== undefined && content !== false;

  return (
    <div className={`row${wide ? " is-wide" : ""}${mark ? " has-mark" : ""}`}>
      {mark && <span className="block-mark">{mark}</span>}
      <div className="row-text">
        {isSingleControl ? (
          <label className="row-label" id={labelId} htmlFor={controlId}>
            {label}
          </label>
        ) : (
          <div className="row-label" id={labelId}>
            {label}
          </div>
        )}
        {hint && (
          <div className="row-hint" id={hintId}>
            {hint}
          </div>
        )}
      </div>
      <div
        className="row-control"
        role={!isSingleControl && hasControl ? "group" : undefined}
        aria-labelledby={!isSingleControl && hasControl ? labelId : undefined}
        aria-describedby={!isSingleControl && hasControl ? hintId : undefined}
      >
        {content}
      </div>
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
  id,
  ariaLabel,
  ariaDescribedBy,
  values,
  separator,
  rows = 3,
  className,
  placeholder,
  spellCheck = false,
  onChange,
}: {
  id?: string;
  ariaLabel?: string;
  ariaDescribedBy?: string;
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

  useEffect(() => {
    const parsed = parseListText(raw, separator);
    if (!sameList(parsed, values)) {
      setRaw(values.join(joiner));
    }
  }, [values, separator, joiner]);

  return (
    <textarea
      id={id}
      aria-label={ariaLabel}
      aria-describedby={ariaDescribedBy}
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
  id,
  ariaLabel,
  ariaDescribedBy,
  value,
  min,
  max,
  fallback,
  className = "narrow",
  onChange,
}: {
  id?: string;
  ariaLabel?: string;
  ariaDescribedBy?: string;
  value: number;
  min: number;
  max: number;
  fallback?: number;
  className?: string;
  onChange: (next: number) => void;
}) {
  const [raw, setRaw] = useState(() => String(value));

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
      id={id}
      aria-label={ariaLabel}
      aria-describedby={ariaDescribedBy}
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
  id,
  value,
  ariaLabel,
  ariaDescribedBy,
  onChange,
}: {
  id?: string;
  value: string;
  ariaLabel?: string;
  ariaDescribedBy?: string;
  onChange: (next: string, mode?: SaveMode) => void;
}) {
  return (
    <span className="inline" style={{ width: "auto" }}>
      <input
        id={id}
        type="time"
        value={value}
        aria-label={ariaLabel}
        aria-describedby={ariaDescribedBy}
        onChange={(e) => onChange(e.target.value, "debounced")}
      />
      {value && (
        <button
          type="button"
          className="btn"
          style={{ padding: "5px 9px", fontSize: "12px" }}
          title="Очистить время"
          aria-label="Очистить время"
          onClick={() => onChange("", "immediate")}
        >
          ×
        </button>
      )}
    </span>
  );
}

/**
 * Inline two-step confirmation button for destructive actions.
 * First click reveals Confirm + Cancel inline; Escape, Cancel, focus leaving,
 * or clicking outside restores the original button without invoking onConfirm.
 */
export function ConfirmButton({
  label,
  confirmLabel = "Удалить?",
  cancelLabel = "Отмена",
  onConfirm,
  disabled = false,
  className = "btn btn-danger",
  confirmClassName = "btn btn-danger",
  ariaLabel,
  title,
}: {
  label: string;
  confirmLabel?: string;
  cancelLabel?: string;
  onConfirm: () => void | Promise<void>;
  disabled?: boolean;
  className?: string;
  confirmClassName?: string;
  ariaLabel?: string;
  title?: string;
}) {
  const [armed, setArmed] = useState(false);
  const [busy, setBusy] = useState(false);
  const wrapRef = useRef<HTMLSpanElement>(null);
  const confirmRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (disabled && armed) setArmed(false);
  }, [disabled, armed]);

  useEffect(() => {
    if (!armed) return;
    confirmRef.current?.focus();

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        setArmed(false);
      }
    };
    const onMouseDown = (e: MouseEvent) => {
      if (wrapRef.current && !wrapRef.current.contains(e.target as Node)) {
        setArmed(false);
      }
    };

    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("mousedown", onMouseDown);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("mousedown", onMouseDown);
    };
  }, [armed]);

  const handleConfirm = async () => {
    if (busy || disabled) return;
    setBusy(true);
    setArmed(false);
    try {
      await onConfirm();
    } finally {
      setBusy(false);
    }
  };

  if (!armed) {
    return (
      <button
        type="button"
        className={className}
        disabled={disabled || busy}
        aria-label={ariaLabel}
        title={title}
        onClick={() => setArmed(true)}
      >
        {label}
      </button>
    );
  }

  return (
    <span
      ref={wrapRef}
      className="confirm-inline"
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          e.stopPropagation();
          setArmed(false);
        }
      }}
      onBlur={(e) => {
        if (!wrapRef.current?.contains(e.relatedTarget as Node | null)) {
          setArmed(false);
        }
      }}
    >
      <button
        ref={confirmRef}
        type="button"
        className={confirmClassName}
        disabled={disabled || busy}
        onClick={() => void handleConfirm()}
      >
        {confirmLabel}
      </button>
      <button type="button" className="btn" disabled={busy} onClick={() => setArmed(false)}>
        {cancelLabel}
      </button>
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
    <RadioGroup
      value={value}
      options={options.map((o) => o.id)}
      onChange={onChange}
      label={label}
      className="segmented"
    >
      {options.map((o) => (
        <RadioItem key={o.id} value={o.id} className={value === o.id ? "is-on" : ""}>
          {value === o.id && (
            <motion.span
              layoutId={`seg-${label}`}
              className="segmented-thumb"
              transition={{ type: "spring", stiffness: 500, damping: 38 }}
            />
          )}
          <span className="segmented-text">{o.label}</span>
        </RadioItem>
      ))}
    </RadioGroup>
  );
}
