import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { confirm } from "@tauri-apps/plugin-dialog";

export type Weights = {
  click: number;
  pos: number;
  neg: number;
  tag: number;
  tagNormExp: number;
  contribPosBase: number;
  contribPosFb: number;
  contribPosClick: number;
  contribNeg: number;
  contribZeroClick: number;
};

export type Settings = {
  previewEnabled: boolean;
  cacheLimitMb: number;
  weights: Weights;
};

/** 与后端 `Weights::default()` 保持一致（需求文档 5.1 / 5.2 建议值） */
const DEFAULT_WEIGHTS: Weights = {
  click: 0.35,
  pos: 2.2,
  neg: 2.5,
  tag: 1.2,
  tagNormExp: 0.35,
  contribPosBase: 1.0,
  contribPosFb: 0.6,
  contribPosClick: 0.15,
  contribNeg: 1.2,
  contribZeroClick: 0.05,
};

const DEFAULT_SETTINGS: Settings = {
  previewEnabled: true,
  cacheLimitMb: 2048,
  weights: DEFAULT_WEIGHTS,
};

const WEIGHT_FIELDS: { key: keyof Weights; label: string; hint: string }[] = [
  { key: "click", label: "点击数权重", hint: "0.35 · ln(1+点击)" },
  { key: "pos", label: "正反馈权重", hint: "2.2 · ln(1+分数)" },
  { key: "neg", label: "负反馈权重", hint: "2.5 · 分数（线性）" },
  { key: "tag", label: "标签匹配总权重", hint: "1.2 · Σ亲和度 / |T|^指数" },
  { key: "tagNormExp", label: "标签数量归一化指数", hint: "|T| 的指数，默认 0.35" },
  { key: "contribPosBase", label: "标签贡献·正反馈基础值", hint: "默认 1.0" },
  { key: "contribPosFb", label: "标签贡献·赞系数", hint: "0.6 · ln(1+分数)" },
  { key: "contribPosClick", label: "标签贡献·点击系数", hint: "0.15 · ln(1+点击)" },
  { key: "contribNeg", label: "标签贡献·踩系数", hint: "1.2 · 分数（负值）" },
  { key: "contribZeroClick", label: "标签贡献·零分点击系数", hint: "0.05 · ln(1+点击)" },
];

type Props = {
  onClose: () => void;
  onSaved: (message: string) => void;
  /** 对当前列表重新排队抽帧 */
  onRebuildPreviews: () => Promise<void>;
};

export default function SettingsPanel({ onClose, onSaved, onRebuildPreviews }: Props) {
  const [settings, setSettings] = useState<Settings>(DEFAULT_SETTINGS);
  const [loaded, setLoaded] = useState(false);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    void invoke<Settings>("get_settings")
      .then((value) => {
        setSettings(value);
        setLoaded(true);
      })
      .catch(() => setLoaded(true));
  }, []);

  function updateWeight(key: keyof Weights, raw: string) {
    const value = Number(raw);
    setSettings((prev) => ({
      ...prev,
      weights: { ...prev.weights, [key]: Number.isFinite(value) ? value : 0 },
    }));
  }

  async function handleSave() {
    setBusy(true);
    try {
      await invoke("save_settings", { settings });
      onSaved("设置已保存，刷新推荐后生效");
      onClose();
    } catch (e) {
      onSaved(String(e));
    } finally {
      setBusy(false);
    }
  }

  /** 重建预览：会让现有帧失效并重新排队，先确认 */
  async function handleRebuild() {
    const ok = await confirm(
      "确定对当前列表重新抽取预览？已有缓存会被覆盖，视频较多时需要较长时间。",
      { title: "重建预览", kind: "warning", okLabel: "开始", cancelLabel: "取消" },
    );
    if (!ok) return;
    setBusy(true);
    try {
      await onRebuildPreviews();
    } finally {
      setBusy(false);
    }
  }

  /** 重置权重：会丢弃当前自定义数值，先确认 */
  async function handleResetWeights() {
    const ok = await confirm("确定把推荐权重恢复为文档建议值？当前自定义的数值会丢失。", {
      title: "重置权重",
      kind: "warning",
      okLabel: "重置",
      cancelLabel: "取消",
    });
    if (!ok) return;
    setSettings((prev) => ({ ...prev, weights: { ...DEFAULT_WEIGHTS } }));
  }

  async function handleClearCache() {
    const ok = await confirm("确定清空全部抽帧缓存？所有悬停预览将失效，需要重新抽取才能恢复。", {
      title: "清空缓存",
      kind: "warning",
      okLabel: "清空",
      cancelLabel: "取消",
    });
    if (!ok) return;
    setBusy(true);
    try {
      await invoke("clear_previews");
      onSaved("抽帧缓存已清空");
    } catch (e) {
      onSaved(String(e));
    } finally {
      setBusy(false);
    }
  }

  async function handleRescan() {
    setBusy(true);
    try {
      const marked = await invoke<number>("rescan_missing");
      onSaved(`已检查文件有效性，新标记 ${marked} 个失效`);
    } catch (e) {
      onSaved(String(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="modal-mask" onClick={onClose}>
      <div className="modal" onClick={(e) => e.stopPropagation()}>
        <header className="modal-head">
          <span>设置</span>
          <button className="icon-btn" onClick={onClose}>
            ×
          </button>
        </header>

        <div className="modal-body">
          <section>
            <h4>文件维护</h4>
            <div className="field">
              <span>检查路径有效性</span>
              <button onClick={() => void handleRescan()} disabled={busy}>
                扫描全部记录
              </button>
            </div>
            <p className="field-hint">
              扫描所有已导入记录的源文件路径，不存在则标记为失效，之后可在工具栏「文件失效」筛选中查看。
            </p>
          </section>

          <section>
            <h4>抽帧与缓存</h4>
            <label className="field switch-field">
              <input
                type="checkbox"
                checked={settings.previewEnabled}
                onChange={(e) => {
                  // 同上：先取 checked，避免 updater 延迟执行时读到已失效的 currentTarget
                  const checked = e.currentTarget.checked;
                  setSettings((prev) => ({ ...prev, previewEnabled: checked }));
                }}
              />
              <span>启用后台抽帧与悬停预览</span>
            </label>
            <label className="field">
              <span>缓存上限（MB）</span>
              <input
                type="number"
                min={0}
                step={128}
                value={settings.cacheLimitMb}
                onChange={(e) => {
                  // 注意：必须在事件回调内先取出 value。
                  // 把 e.currentTarget 带进 setState 的 updater 里，回调延迟执行时它已是 null，
                  // 会抛异常让整棵组件树卸载（表现为界面黑屏）。
                  const raw = e.currentTarget.value;
                  const parsed = Number(raw);
                  const safe = Number.isFinite(parsed)
                    ? Math.min(Math.max(parsed, 0), 1_048_576)
                    : 0;
                  setSettings((prev) => ({ ...prev, cacheLimitMb: safe }));
                }}
              />
            </label>
            <div className="field">
              <span>清空缓存</span>
              <button onClick={() => void handleClearCache()} disabled={busy}>
                清空全部抽帧缓存
              </button>
            </div>
            <div className="field">
              <span>重建预览</span>
              <button onClick={() => void handleRebuild()} disabled={busy}>
                重新抽取当前列表
              </button>
            </div>
            <p className="field-hint">
              超出上限时按最旧目录自动淘汰。清空缓存后，用「重新抽取当前列表」恢复当前筛选结果的预览。
            </p>
          </section>

          <section>
            <h4>推荐权重</h4>
            <div className="weight-grid">
              {WEIGHT_FIELDS.map((field) => (
                <label key={field.key} className="field" title={field.hint}>
                  <span>{field.label}</span>
                  <input
                    type="number"
                    step={0.05}
                    value={settings.weights[field.key]}
                    onChange={(e) => updateWeight(field.key, e.currentTarget.value)}
                  />
                </label>
              ))}
            </div>
            <div className="field">
              <span>恢复默认</span>
              <button onClick={() => void handleResetWeights()}>重置为文档建议值</button>
            </div>
          </section>
        </div>

        <footer className="modal-foot">
          <button onClick={onClose}>取消</button>
          <button className="primary" onClick={() => void handleSave()} disabled={!loaded || busy}>
            保存
          </button>
        </footer>
      </div>
    </div>
  );
}
