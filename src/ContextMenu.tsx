import { useEffect, useLayoutEffect, useRef, useState } from "react";

export type MenuItem =
  | { type: "separator" }
  | {
      type: "item";
      label: string;
      danger?: boolean;
      disabled?: boolean;
      onClick: () => void;
    }
  | { type: "submenu"; label: string; items: MenuItem[]; disabled?: boolean };

export type MenuState = { x: number; y: number; items: MenuItem[] };

type Props = {
  state: MenuState | null;
  onClose: () => void;
};

/**
 * 通用右键菜单。位置靠近视口边缘时自动翻转，避免被裁掉。
 * 子菜单在父项右侧展开，超高时可滚动。
 */
export default function ContextMenu({ state, onClose }: Props) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<{ left: number; top: number } | null>(null);
  const [openSub, setOpenSub] = useState<number | null>(null);

  useLayoutEffect(() => {
    if (!state) {
      setPos(null);
      setOpenSub(null);
      return;
    }
    const el = ref.current;
    if (!el) return;
    const width = el.offsetWidth;
    const height = el.offsetHeight;
    const margin = 8;

    let left = state.x;
    let top = state.y;
    if (left + width > window.innerWidth - margin) {
      left = Math.max(margin, state.x - width);
    }
    if (top + height > window.innerHeight - margin) {
      top = Math.max(margin, window.innerHeight - height - margin);
    }
    setPos({ left, top });
  }, [state]);

  useEffect(() => {
    if (!state) return;
    function onMouseDown(event: MouseEvent) {
      if (ref.current && !ref.current.contains(event.target as Node)) onClose();
    }
    function onKeyDown(event: KeyboardEvent) {
      if (event.key === "Escape") onClose();
    }
    window.addEventListener("mousedown", onMouseDown);
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("resize", onClose);
    return () => {
      window.removeEventListener("mousedown", onMouseDown);
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("resize", onClose);
    };
  }, [state, onClose]);

  if (!state) return null;

  function renderItems(items: MenuItem[]) {
    return items.map((item, index) => {
      if (item.type === "separator") {
        return <div key={index} className="menu-sep" />;
      }
      if (item.type === "submenu") {
        return (
          <div
            key={index}
            className={`menu-item submenu ${item.disabled ? "disabled" : ""}`}
            onMouseEnter={() => !item.disabled && setOpenSub(index)}
            onMouseLeave={() => setOpenSub((prev) => (prev === index ? null : prev))}
          >
            <span>{item.label}</span>
            <span className="menu-arrow">›</span>
            {openSub === index && !item.disabled && (
              <div className="menu-sub">{renderItems(item.items)}</div>
            )}
          </div>
        );
      }
      return (
        <button
          key={index}
          className={`menu-item ${item.danger ? "danger" : ""}`}
          disabled={item.disabled}
          onClick={() => {
            onClose();
            item.onClick();
          }}
        >
          {item.label}
        </button>
      );
    });
  }

  return (
    <div
      ref={ref}
      className="context-menu"
      style={{
        left: pos?.left ?? state.x,
        top: pos?.top ?? state.y,
        opacity: pos ? 1 : 0,
      }}
      onContextMenu={(e) => e.preventDefault()}
    >
      {renderItems(state.items)}
    </div>
  );
}
