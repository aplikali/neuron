import { useEffect, useRef, useState, type ReactNode } from "react";
import { Icon } from "../icons";

/** The title of a section, which opens a menu to switch to another item of the section. */
export function Switcher({
  lead,
  title,
  className = "",
  children,
}: {
  /** Shown before the title: a profile tile, a layer's color, a device icon. */
  lead: ReactNode;
  /** `compact`: a small one, in a row of a card. */
  className?: string;
  title: string;
  /** The menu; `close` closes it. */
  children: (close: () => void) => ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const outside = (e: MouseEvent) => {
      if (!root.current?.contains(e.target as Node)) setOpen(false);
    };
    const escape = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        setOpen(false);
      }
    };
    window.addEventListener("mousedown", outside);
    window.addEventListener("keydown", escape, true);
    return () => {
      window.removeEventListener("mousedown", outside);
      window.removeEventListener("keydown", escape, true);
    };
  }, [open]);

  return (
    <div className={`switcher ${className}`} ref={root}>
      <button className={`trigger ${open ? "open" : ""}`} aria-expanded={open} onClick={() => setOpen(!open)}>
        {lead}
        <span className="tname">{title}</span>
        <Icon name="chevronDown" className="dd" />
      </button>
      {open && <div className="menu">{children(() => setOpen(false))}</div>}
    </div>
  );
}

/** A menu entry that asks for a second click before doing something that cannot be undone. */
export function ConfirmItem({
  label,
  confirm,
  disabled,
  onConfirm,
}: {
  label: string;
  confirm: string;
  disabled?: string;
  onConfirm: () => void;
}) {
  const [armed, setArmed] = useState(false);
  return (
    <button
      className={`opt danger ${armed ? "armed" : ""}`}
      disabled={!!disabled}
      title={disabled}
      onClick={() => (armed ? onConfirm() : setArmed(true))}
    >
      <span className="nm">{armed ? confirm : label}</span>
    </button>
  );
}

/** The title of a switcher, edited in place; Enter or Escape ends. */
export function Rename({
  lead,
  value,
  onChange,
  onDone,
}: {
  lead: ReactNode;
  value: string;
  onChange: (value: string) => void;
  onDone: () => void;
}) {
  return (
    <span className="trigger renaming">
      {lead}
      <input
        className="inline"
        value={value}
        autoFocus
        spellCheck={false}
        onFocus={(e) => e.target.select()}
        onChange={(e) => onChange(e.target.value)}
        onBlur={onDone}
        onKeyDown={(e) => (e.key === "Enter" || e.key === "Escape") && e.currentTarget.blur()}
      />
    </span>
  );
}
