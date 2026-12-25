import {
  type CSSProperties,
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
  type Ref,
  type SyntheticEvent,
  useCallback,
  useLayoutEffect,
  useRef,
} from "react";

const FOCUSABLE_SELECTOR =
  'a[href], button:not([disabled]), input:not([disabled]):not([type="hidden"]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

function getFocusable(root: HTMLElement): HTMLElement[] {
  return Array.from(root.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR)).filter(
    (el) => el.offsetParent !== null || el === document.activeElement,
  );
}

export interface ModalDialogProps {
  open?: boolean;
  onClose: () => void;
  ariaLabel?: string;
  ariaLabelledBy?: string;
  className?: string;
  style?: CSSProperties;
  dialogRef?: Ref<HTMLDialogElement>;
  children: ReactNode;
}

export function isBackdropClick(
  clientX: number,
  clientY: number,
  rect: Pick<DOMRect, "left" | "right" | "top" | "bottom">,
): boolean {
  return clientX < rect.left || clientX > rect.right || clientY < rect.top || clientY > rect.bottom;
}

/**
 * Shared modal dialog primitive backed by native HTML `<dialog>` + `showModal()`.
 * Provides top-layer rendering, background inertness, native Tab focus trapping,
 * Escape close, backdrop click dismissal, and reliable trigger focus restoration.
 */
export function ModalDialog({
  open = true,
  onClose,
  ariaLabel,
  ariaLabelledBy,
  className,
  style,
  dialogRef,
  children,
}: ModalDialogProps) {
  const internalRef = useRef<HTMLDialogElement | null>(null);
  const previousFocusRef = useRef<HTMLElement | null>(null);

  const setRefs = useCallback(
    (node: HTMLDialogElement | null) => {
      internalRef.current = node;
      if (typeof dialogRef === "function") {
        dialogRef(node);
      } else if (dialogRef && "current" in dialogRef) {
        (dialogRef as { current: HTMLDialogElement | null }).current = node;
      }
    },
    [dialogRef],
  );

  useLayoutEffect(() => {
    const el = internalRef.current;
    if (!el || !open) return;

    const active = document.activeElement;
    previousFocusRef.current = active instanceof HTMLElement && !el.contains(active) ? active : null;

    if (!el.open) {
      if (typeof el.showModal === "function") {
        el.showModal();
      } else {
        el.setAttribute("open", "");
      }
    }

    return () => {
      if (el.open) {
        if (typeof el.close === "function") {
          el.close();
        } else {
          el.removeAttribute("open");
        }
      }
      const prev = previousFocusRef.current;
      previousFocusRef.current = null;
      if (prev && prev.isConnected) {
        prev.focus();
      }
    };
  }, [open]);

  const handleCancel = (e: SyntheticEvent<HTMLDialogElement>) => {
    e.preventDefault();
    onClose();
  };

  const handleKeyDown = (e: KeyboardEvent<HTMLDialogElement>) => {
    if (e.key !== "Tab") return;
    const el = internalRef.current;
    if (!el) return;
    const focusables = getFocusable(el);
    if (focusables.length === 0) {
      e.preventDefault();
      return;
    }
    const first = focusables[0]!;
    const last = focusables[focusables.length - 1]!;
    const active = document.activeElement as HTMLElement | null;
    if (e.shiftKey) {
      if (!active || active === first || !el.contains(active)) {
        e.preventDefault();
        last.focus();
      }
    } else if (!active || active === last || !el.contains(active)) {
      e.preventDefault();
      first.focus();
    }
  };

  const handlePointerDown = (e: PointerEvent<HTMLDialogElement>) => {
    if (e.target !== e.currentTarget) return;
    if (isBackdropClick(e.clientX, e.clientY, e.currentTarget.getBoundingClientRect())) {
      e.preventDefault();
      onClose();
    }
  };

  return (
    <dialog
      ref={setRefs}
      className={className}
      style={style}
      aria-modal="true"
      aria-label={ariaLabel}
      aria-labelledby={ariaLabelledBy}
      onCancel={handleCancel}
      onKeyDown={handleKeyDown}
      onPointerDown={handlePointerDown}
    >
      {children}
    </dialog>
  );
}
