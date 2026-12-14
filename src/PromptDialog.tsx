import { useEffect, useState } from "react";

type Props = {
  title: string;
  label: string;
  defaultValue?: string;
  placeholder?: string;
  confirmLabel?: string;
  onSubmit: (value: string) => void;
  onClose: () => void;
};

/** 单行输入弹窗，用于重命名显示名称这类需要文本输入的操作。 */
export default function PromptDialog({
  title,
  label,
  defaultValue = "",
  placeholder,
  confirmLabel = "确定",
  onSubmit,
  onClose,
}: Props) {
  const [value, setValue] = useState(defaultValue);

  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (event.key === "Escape") onClose();
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [onClose]);

  return (
    <div className="modal-mask" onClick={onClose}>
      <div className="modal modal-narrow" onClick={(e) => e.stopPropagation()}>
        <header className="modal-head">
          <span>{title}</span>
          <button className="icon-btn" onClick={onClose}>
            ×
          </button>
        </header>
        <div className="modal-body">
          <label className="field column">
            <span>{label}</span>
            <input
              autoFocus
              value={value}
              placeholder={placeholder}
              onChange={(e) => setValue(e.currentTarget.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  onSubmit(value);
                }
              }}
            />
          </label>
          <p className="field-hint">留空则恢复显示原始文件名。</p>
        </div>
        <footer className="modal-foot">
          <button onClick={onClose}>取消</button>
          <button className="primary" onClick={() => onSubmit(value)}>
            {confirmLabel}
          </button>
        </footer>
      </div>
    </div>
  );
}
