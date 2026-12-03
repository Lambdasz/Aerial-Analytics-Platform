import { useEffect, useRef, useState } from "react";
import { Icon, type IconName } from "@blueprintjs/core";

export interface SelectOption {
  value: string;
  label: string;
}

interface M11SelectProps {
  value: string;
  options: readonly SelectOption[];
  onChange: (value: string) => void;
  ariaLabel: string;
  icon?: IconName;
  disabled?: boolean;
  align?: "left" | "right";
}

/**
 * Unified dropdown matching the global ProjectSwitcher trigger aesthetic,
 * with a slightly bolder border and crisp popover menu.
 */
export function M11Select({
  value,
  options,
  onChange,
  ariaLabel,
  icon,
  disabled = false,
  align = "right",
}: M11SelectProps) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (event: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(event.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") setOpen(false);
    };
    window.addEventListener("mousedown", onPointerDown);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("mousedown", onPointerDown);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);

  const selected = options.find((opt) => opt.value === value) ?? options[0];

  return (
    <div className="m11-dropdown" ref={rootRef}>
      <button
        type="button"
        className="m11-dropdown__trigger"
        aria-label={ariaLabel}
        aria-haspopup="listbox"
        aria-expanded={open}
        disabled={disabled}
        onClick={() => setOpen((prev) => !prev)}
      >
        {icon && <Icon icon={icon} size={13} className="m11-dropdown__icon" />}
        <span className="m11-dropdown__label">{selected?.label ?? value}</span>
        <Icon
          icon="chevron-down"
          size={13}
          className={`m11-dropdown__chev${open ? " m11-dropdown__chev--open" : ""}`}
        />
      </button>

      {open && (
        <div
          className={`m11-dropdown__menu m11-dropdown__menu--${align}`}
          role="listbox"
          aria-label={ariaLabel}
        >
          {options.map((opt) => {
            const active = opt.value === value;
            return (
              <button
                key={opt.value}
                type="button"
                role="option"
                aria-selected={active}
                className={`m11-dropdown__item${active ? " m11-dropdown__item--active" : ""}`}
                onClick={() => {
                  onChange(opt.value);
                  setOpen(false);
                }}
              >
                <span className="m11-dropdown__item-text">{opt.label}</span>
                {active && <Icon icon="tick" size={13} />}
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}
