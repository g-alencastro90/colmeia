import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { ReactNode } from "react";
import { createPortal } from "react-dom";
import { Icon } from "../icons";

export type MenuItem =
  | { divider: true }
  | {
      label: string;
      onClick: () => void;
      icon?: ReactNode;
      danger?: boolean;
      disabled?: boolean;
      checked?: boolean;
      /** cor de uma bolinha antes do rótulo (var CSS) */
      dot?: string;
    };

export type MenuState = {
  anchor: DOMRect;
  items: MenuItem[];
  align?: "start" | "end";
};

export function Menu({ anchor, items, align = "start", onClose }: MenuState & { onClose: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<{ left: number; top: number } | null>(null);

  // posiciona abaixo do âncora; vira para cima se não couber; mantém dentro da janela
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const { width, height } = el.getBoundingClientRect();
    const gap = 4;
    let left = align === "end" ? anchor.right - width : anchor.left;
    let top = anchor.bottom + gap;
    if (top + height > window.innerHeight - 8) top = Math.max(8, anchor.top - height - gap);
    left = Math.min(Math.max(8, left), window.innerWidth - width - 8);
    setPos({ left, top });
  }, [anchor, align, items]);

  useEffect(() => {
    const down = (e: MouseEvent) => {
      if (!ref.current?.contains(e.target as Node)) onClose();
    };
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    document.addEventListener("mousedown", down);
    document.addEventListener("keydown", key);
    window.addEventListener("resize", onClose);
    window.addEventListener("scroll", onClose, true);
    return () => {
      document.removeEventListener("mousedown", down);
      document.removeEventListener("keydown", key);
      window.removeEventListener("resize", onClose);
      window.removeEventListener("scroll", onClose, true);
    };
  }, [onClose]);

  return createPortal(
    <div
      className="menu"
      role="menu"
      ref={ref}
      style={{ left: pos?.left ?? 0, top: pos?.top ?? 0, visibility: pos ? "visible" : "hidden" }}
    >
      {items.map((it, i) =>
        "divider" in it ? (
          <hr key={i} />
        ) : (
          <button
            key={i}
            role="menuitem"
            className={(it.danger ? "danger " : "") + (it.disabled ? "disabled" : "")}
            disabled={it.disabled}
            onClick={() => {
              onClose();
              it.onClick();
            }}
          >
            {it.dot && <span className="dot" style={{ background: it.dot }} />}
            {it.icon && <span className="mi">{it.icon}</span>}
            <span className="ml">{it.label}</span>
            {it.checked && <Icon name="check" size={15} />}
          </button>
        ),
      )}
    </div>,
    document.body,
  );
}
