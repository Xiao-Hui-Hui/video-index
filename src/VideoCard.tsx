import { useEffect, useRef, useState } from "react";
import type { MouseEvent as ReactMouseEvent } from "react";
import { invoke } from "@tauri-apps/api/core";

export type Tag = { id: number; name: string; videoCount: number };

export type Video = {
  id: number;
  filePath: string;
  fileName: string;
  /** 用户自定义显示名，为空时用 fileName */
  displayName: string | null;
  fileSize: number;
  durationSec: number | null;
  isMissing: boolean;
  feedbackScore: number;
  clickCount: number;
  previewDir: string | null;
  previewStatus: string;
  createdAt: number;
  lastPlayedAt: number | null;
  tags: Tag[];
};

/** 悬停多久后开始轮播（毫秒） */
const HOVER_DELAY = 300;
/** 轮播帧切换间隔（毫秒） */
const FRAME_INTERVAL = 500;

/** 点赞 / 点踩图标（同一路径上下翻转复用） */
function ThumbIcon({ down }: { down?: boolean }) {
  return (
    <svg
      className="thumb-icon"
      viewBox="0 0 24 24"
      width="15"
      height="15"
      fill="currentColor"
      style={down ? { transform: "scaleY(-1)" } : undefined}
      aria-hidden="true"
    >
      <path d="M2 10h3v10H2a1 1 0 0 1-1-1v-8a1 1 0 0 1 1-1zm4 0 4.6-7.3a1 1 0 0 1 1.4-.3l.1.1a2 2 0 0 1 .7 2.3L12 9h6.5a2.5 2.5 0 0 1 2.4 3l-1.4 6A2.5 2.5 0 0 1 17 20H6V10z" />
    </svg>
  );
}

export function formatDuration(sec: number | null) {
  if (!sec) return "--:--";
  const h = Math.floor(sec / 3600);
  const m = Math.floor((sec % 3600) / 60);
  const s = sec % 60;
  const mm = String(m).padStart(2, "0");
  const ss = String(s).padStart(2, "0");
  return h > 0 ? `${h}:${mm}:${ss}` : `${mm}:${ss}`;
}

export function formatSize(bytes: number) {
  if (!bytes) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value.toFixed(value >= 10 || unit === 0 ? 0 : 1)} ${units[unit]}`;
}

type Props = {
  video: Video;
  selected: boolean;
  onToggleSelect: (id: number) => void;
  onPlay: (video: Video) => void;
  onScore: (video: Video, delta: number) => void;
  onRemoveTag: (video: Video, tagId: number) => void;
  onRelocate: (video: Video) => void;
  onRemove: (video: Video) => void;
  /** 按下卡片时记录拖拽起点，用于拖到左侧标签打标 */
  onCardMouseDown: (video: Video, event: ReactMouseEvent) => void;
  onContextMenu: (video: Video, event: ReactMouseEvent) => void;
};

export default function VideoCard({
  video,
  selected,
  onToggleSelect,
  onPlay,
  onScore,
  onRemoveTag,
  onRelocate,
  onRemove,
  onCardMouseDown,
  onContextMenu,
}: Props) {
  const [frames, setFrames] = useState<string[]>([]);
  const [frameIndex, setFrameIndex] = useState(-1);
  const hoverTimer = useRef<number | null>(null);
  const cycleTimer = useRef<number | null>(null);
  const lastPlayRef = useRef(0);

  // 预览就绪后懒加载第一帧作为封面
  useEffect(() => {
    if (video.previewStatus !== "ready" || frames.length > 0) return;
    let cancelled = false;
    void invoke<string[]>("get_preview_frames", { videoId: video.id }).then((list) => {
      if (!cancelled) setFrames(list);
    });
    return () => {
      cancelled = true;
    };
  }, [video.previewStatus, video.id, frames.length]);

  // 状态回到 pending 说明缓存被作废（重新绑定文件或手动重建），
  // 必须清掉内存里的旧帧，否则 ready 之后仍会显示上一个文件的画面。
  useEffect(() => {
    if (video.previewStatus === "pending") {
      setFrames([]);
      setFrameIndex(-1);
    }
  }, [video.previewStatus]);

  useEffect(
    () => () => {
      if (hoverTimer.current) window.clearTimeout(hoverTimer.current);
      if (cycleTimer.current) window.clearInterval(cycleTimer.current);
    },
    [],
  );

  function stopCycle() {
    if (cycleTimer.current) {
      window.clearInterval(cycleTimer.current);
      cycleTimer.current = null;
    }
  }

  function handleEnter() {
    if (video.previewStatus !== "ready") return;
    if (hoverTimer.current) window.clearTimeout(hoverTimer.current);

    // 提前把帧取到内存，避免到点后才开始 IPC 往返
    if (frames.length === 0) {
      void invoke<string[]>("get_preview_frames", { videoId: video.id }).then(setFrames);
    }

    // 悬停未满延迟就移出则取消，不触发帧切换
    hoverTimer.current = window.setTimeout(() => {
      hoverTimer.current = null;
      void (async () => {
        let list = frames;
        if (list.length === 0) {
          list = await invoke<string[]>("get_preview_frames", { videoId: video.id });
          setFrames(list);
        }
        if (list.length < 2) return;

        setFrameIndex(0);
        let cursor = 0;
        stopCycle();
        cycleTimer.current = window.setInterval(() => {
          cursor = (cursor + 1) % list.length;
          setFrameIndex(cursor);
        }, FRAME_INTERVAL);
      })();
    }, HOVER_DELAY);
  }

  function handleLeave() {
    if (hoverTimer.current) {
      window.clearTimeout(hoverTimer.current);
      hoverTimer.current = null;
    }
    stopCycle();
    setFrameIndex(-1);
  }

  const cover = frameIndex >= 0 ? frames[frameIndex] : frames[0];

  /** 封面单击播放。600ms 内重复触发会被忽略，避免变成双击时连开两个播放器。 */
  function requestPlay() {
    if (video.isMissing) return;
    const now = Date.now();
    if (now - lastPlayRef.current < 600) return;
    lastPlayRef.current = now;
    onPlay(video);
  }

  /**
   * 卡片内动作按钮的统一处理。
   * 按住 Ctrl 时不执行动作、也不阻止冒泡，让这次点击退化为「多选」，避免误触点赞或播放。
   */
  function action(event: ReactMouseEvent, run: () => void) {
    if (event.ctrlKey || event.metaKey) return;
    event.stopPropagation();
    run();
  }

  return (
    <article
      className={`card ${selected ? "selected" : ""}`}
      onClick={() => onToggleSelect(video.id)}
      onMouseDown={(e) => onCardMouseDown(video, e)}
      onContextMenu={(e) => onContextMenu(video, e)}
      onMouseEnter={handleEnter}
      onMouseLeave={handleLeave}
    >
      <div
        className="cover"
        title={video.isMissing ? "文件已失效" : "点击播放"}
        onClick={(e) => action(e, requestPlay)}
      >
        {cover ? (
          <img src={cover} alt="" className="cover-img" draggable={false} />
        ) : (
          <span className="cover-name">
            {(video.displayName ?? video.fileName).slice(0, 1).toUpperCase()}
          </span>
        )}
        <span className="duration">{formatDuration(video.durationSec)}</span>
        {video.isMissing && <span className="missing">文件失效</span>}
        {video.previewStatus === "pending" && <span className="preview-flag">抽帧中</span>}
        {!video.isMissing && (
          <span className="cover-play" aria-hidden="true">
            <svg viewBox="0 0 24 24" width="34" height="34" fill="currentColor">
              <path d="M8 5.14v13.72L19 12 8 5.14z" />
            </svg>
          </span>
        )}
      </div>
      <div className="card-body">
        <div className="title" title={video.filePath}>
          {video.displayName ?? video.fileName}
        </div>
        <div className="meta">
          <span>{formatSize(video.fileSize)}</span>
          <span>点击 {video.clickCount}</span>
        </div>
        <div className="tags">
          {video.tags.map((tag) => (
            <span key={tag.id} className="chip">
              {tag.name}
              <button onClick={(e) => action(e, () => onRemoveTag(video, tag.id))}>×</button>
            </span>
          ))}
        </div>
        <div className="actions">
          {video.isMissing ? (
            <>
              <button className="play-btn" onClick={(e) => action(e, () => onRelocate(video))}>
                重新定位
              </button>
              <button
                className="play-btn danger"
                onClick={(e) => action(e, () => onRemove(video))}
              >
                移除记录
              </button>
            </>
          ) : (
            <>
              <button
                className="vote-btn up"
                title="点赞 +1"
                onClick={(e) => action(e, () => onScore(video, 1))}
              >
                <ThumbIcon />
              </button>
              <span
                className={`score ${video.feedbackScore > 0 ? "pos" : video.feedbackScore < 0 ? "neg" : ""}`}
              >
                {video.feedbackScore > 0 ? `+${video.feedbackScore}` : video.feedbackScore}
              </span>
              <button
                className="vote-btn down"
                title="点踩 -1"
                onClick={(e) => action(e, () => onScore(video, -1))}
              >
                <ThumbIcon down />
              </button>
              <button className="play-btn" onClick={(e) => action(e, () => onPlay(video))}>
                播放
              </button>
            </>
          )}
        </div>
      </div>
    </article>
  );
}
