import { useEffect, useState } from "react";
import type { Tag } from "./VideoCard";

type Props = {
  source: Tag;
  tags: Tag[];
  onConfirm: (targetId: number) => void;
  onClose: () => void;
};

/** 合并标签的轻量弹框：只做「选目标 + 确认」，不做列表管理。 */
export default function MergeDialog({ source, tags, onConfirm, onClose }: Props) {
  const others = tags.filter((tag) => tag.id !== source.id);
  const [targetId, setTargetId] = useState("");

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
          <span>合并标签</span>
          <button className="icon-btn" onClick={onClose}>
            ×
          </button>
        </header>

        <div className="modal-body">
          <p className="merge-source">
            源标签：<strong>{source.name}</strong>
            <span className="tag-count">（{source.videoCount} 个视频）</span>
          </p>

          <label className="field column">
            <span>合并到</span>
            <select value={targetId} onChange={(e) => setTargetId(e.currentTarget.value)}>
              <option value="">请选择目标标签</option>
              {others.map((tag) => (
                <option key={tag.id} value={tag.id}>
                  {tag.name}（{tag.videoCount} 个视频）
                </option>
              ))}
            </select>
          </label>

          <p className="field-hint">
            合并后「{source.name}」会被删除，其 {source.videoCount} 个视频归入所选标签，
            已存在的关联自动去重。
          </p>
        </div>

        <footer className="modal-foot">
          <button onClick={onClose}>取消</button>
          <button
            className="primary"
            disabled={!targetId}
            onClick={() => onConfirm(Number(targetId))}
          >
            合并
          </button>
        </footer>
      </div>
    </div>
  );
}
