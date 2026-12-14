import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { MouseEvent as ReactMouseEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { confirm, open } from "@tauri-apps/plugin-dialog";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import VideoCard, { type Tag, type Video } from "./VideoCard";
import SettingsPanel from "./SettingsPanel";
import ContextMenu, { type MenuItem, type MenuState } from "./ContextMenu";
import PromptDialog from "./PromptDialog";
import MergeDialog from "./MergeDialog";
import "./App.css";

type ImportResult = {
  imported: number;
  skippedDuplicate: number;
  skippedInvalid: number;
  errors: string[];
  importedIds: number[];
};

type PreviewEvent = { videoId: number; status: string };

const STATUS_OPTIONS = [
  { value: "all", label: "全部" },
  { value: "positive", label: "正分" },
  { value: "negative", label: "负分" },
  { value: "zero", label: "零分" },
  { value: "untagged", label: "未打标" },
  { value: "missing", label: "文件失效" },
];

const SORT_OPTIONS = [
  { value: "created", label: "导入时间" },
  { value: "recommend", label: "推荐度" },
  { value: "score", label: "评分" },
  { value: "clicks", label: "点击次数" },
  { value: "lastPlayed", label: "最近播放" },
];

const VIDEO_EXTS = [
  "mp4", "mkv", "avi", "mov", "wmv", "flv", "webm", "m4v", "ts", "m2ts", "mpg", "mpeg", "rmvb", "rm", "3gp", "vob",
];

function App() {
  const [videos, setVideos] = useState<Video[]>([]);
  const [tags, setTags] = useState<Tag[]>([]);
  /** 全库视频总数，不随筛选条件变化，用于「全部」计数 */
  const [totalVideos, setTotalVideos] = useState(0);
  const [keyword, setKeyword] = useState("");
  const [status, setStatus] = useState("all");
  const [sort, setSort] = useState("created");
  const [selectedTags, setSelectedTags] = useState<number[]>([]);
  const [tagMatchAll, setTagMatchAll] = useState(false);
  const [selectedVideos, setSelectedVideos] = useState<number[]>([]);
  const [tagInput, setTagInput] = useState("");
  const [message, setMessage] = useState("");
  const [loading, setLoading] = useState(false);
  // 拖拽状态放在 ref 里，避免 mousemove 高频更新触发 React 重渲染抖动
  const dragRef = useRef<{ id: number; name: string; x: number; y: number; moved: boolean } | null>(null);
  const dropTagRef = useRef<number | null>(null);
  const suppressClickRef = useRef(false);
  const searchRef = useRef<HTMLInputElement>(null);
  const tagHeadRef = useRef<HTMLDivElement>(null);
  /** 新建标签气泡的 top，按 + 按钮所在行的实际底部计算 */
  const [popoverTop, setPopoverTop] = useState(78);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [dragging, setDragging] = useState(false);
  /** 当前打开的右键菜单 */
  const [menu, setMenu] = useState<MenuState | null>(null);
  /** 重命名显示名称的弹窗目标 */
  const [renameTarget, setRenameTarget] = useState<Video | null>(null);
  /** 正在合并的源标签 */
  const [mergeSource, setMergeSource] = useState<Tag | null>(null);
  /** 左侧新建标签的输入框是否展开 */
  const [newTagOpen, setNewTagOpen] = useState(false);
  const [newTagName, setNewTagName] = useState("");
  /** 就地重命名的标签 id 与临时文本 */
  const [editingTagId, setEditingTagId] = useState<number | null>(null);
  const [editingTagName, setEditingTagName] = useState("");
  /** 左侧标签栏的名称筛选词 */
  const [tagKeyword, setTagKeyword] = useState("");
  /** 拖拽中的视频（用于显示跟随鼠标的浮层） */
  const [dragGhost, setDragGhost] = useState<{ name: string; x: number; y: number } | null>(null);
  /** 当前悬停的标签行，用于高亮与落点判定 */
  const [dropTagId, setDropTagId] = useState<number | null>(null);

  const refresh = useCallback(async () => {
    setLoading(true);
    try {
      const list = await invoke<Video[]>("list_videos", {
        query: {
          keyword,
          tagIds: selectedTags,
          tagMatchAll,
          status,
          sort,
        },
      });
      setVideos(list);
      setTags(await invoke<Tag[]>("list_tags"));
      setTotalVideos(await invoke<number>("count_videos"));
    } catch (e) {
      setMessage(String(e));
    } finally {
      setLoading(false);
    }
  }, [keyword, selectedTags, tagMatchAll, status, sort]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  // 抽帧完成后就地更新卡片状态，不重排列表
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void listen<PreviewEvent>("preview-updated", (event) => {
      const { videoId, status: nextStatus } = event.payload;
      setVideos((prev) =>
        prev.map((v) => (v.id === videoId ? { ...v, previewStatus: nextStatus } : v)),
      );
    }).then((fn) => {
      unlisten = fn;
    });
    return () => unlisten?.();
  }, []);

  /** 按名称过滤左侧标签，筛选词为空时显示全部 */
  const filteredTags = useMemo(() => {
    const keyword = tagKeyword.trim().toLowerCase();
    if (!keyword) return tags;
    return tags.filter((tag) => tag.name.toLowerCase().includes(keyword));
  }, [tags, tagKeyword]);

  const handleImport = useCallback(
    async (files?: string[]) => {
      let picked = files;
      if (!picked) {
        const selection = await open({
          multiple: true,
          directory: false,
          filters: [{ name: "视频文件", extensions: VIDEO_EXTS }],
        });
        if (!selection) return;
        picked = Array.isArray(selection) ? selection : [selection];
      }
      if (picked.length === 0) return;
      try {
        const result = await invoke<ImportResult>("import_videos", { paths: picked });
        setMessage(
          `导入 ${result.imported} 个，重复跳过 ${result.skippedDuplicate} 个，无效 ${result.skippedInvalid} 个`,
        );
        if (result.importedIds.length > 0) {
          await invoke("start_previews", { videoIds: result.importedIds });
        }
        await refresh();
      } catch (e) {
        setMessage(String(e));
      }
    },
    [refresh],
  );

  // 拖拽导入：Tauri 会拦截原生拖放事件，HTML5 的 dataTransfer.files 拿不到真实路径，
  // 必须用 WebView 的拖放事件才能取到磁盘路径。
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void getCurrentWebview()
      .onDragDropEvent((event) => {
        const payload = event.payload;
        if (payload.type === "enter" || payload.type === "over") {
          setDragging(true);
          return;
        }
        if (payload.type === "leave") {
          setDragging(false);
          return;
        }
        if (payload.type === "drop") {
          setDragging(false);
          if (payload.paths.length > 0) void handleImport(payload.paths);
        }
      })
      .then((fn) => {
        unlisten = fn;
      });
    return () => unlisten?.();
  }, [handleImport]);

  // 全局快捷键：Ctrl+F 聚焦搜索框，Esc 清空搜索词或取消批量选择
  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "f") {
        event.preventDefault();
        const input = searchRef.current;
        if (input) {
          input.focus();
          input.select();
        }
        return;
      }

      // Ctrl+A 选中当前筛选结果中的全部视频；输入框内保留原生全选
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "a") {
        const target = event.target as HTMLElement | null;
        const tagName = target?.tagName;
        if (tagName === "INPUT" || tagName === "TEXTAREA" || target?.isContentEditable) return;
        event.preventDefault();
        setSelectedVideos(videos.map((video) => video.id));
        return;
      }

      if (event.key !== "Escape") return;

      // 焦点在搜索框且有关键词时，优先清空搜索词
      if (document.activeElement === searchRef.current && keyword !== "") {
        event.preventDefault();
        setKeyword("");
        return;
      }

      if (selectedVideos.length === 0) return;
      event.preventDefault();
      setSelectedVideos([]);
      setTagInput("");
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [selectedVideos.length, keyword, videos]);

  // 把卡片拖到左侧标签上完成打标。
  // Tauri 接管了 HTML5 原生拖放事件，所以这里用鼠标事件自行实现。
  useEffect(() => {
    function handleMove(event: MouseEvent) {
      const drag = dragRef.current;
      if (!drag) return;
      if (!drag.moved) {
        const distance = Math.hypot(event.clientX - drag.x, event.clientY - drag.y);
        if (distance < 6) return;
        drag.moved = true;
      }
      setDragGhost({ name: drag.name, x: event.clientX, y: event.clientY });
    }

    function handleUp() {
      const drag = dragRef.current;
      const targetTagId = dropTagRef.current;
      dragRef.current = null;
      dropTagRef.current = null;
      setDragGhost(null);
      setDropTagId(null);

      // 没有真正拖动，按普通点击处理
      if (!drag || !drag.moved) return;

      suppressClickRef.current = true;
      window.setTimeout(() => {
        suppressClickRef.current = false;
      }, 0);

      if (targetTagId !== null) {
        void assignTagByDrag(drag.id, drag.name, targetTagId);
      }
    }

    window.addEventListener("mousemove", handleMove);
    window.addEventListener("mouseup", handleUp);
    return () => {
      window.removeEventListener("mousemove", handleMove);
      window.removeEventListener("mouseup", handleUp);
    };
  }, [tags]);

  async function handleRebuildPreviews() {
    if (videos.length === 0) return;
    try {
      const queued = await invoke<number>("start_previews", {
        videoIds: videos.map((v) => v.id),
      });
      setVideos((prev) => prev.map((v) => ({ ...v, previewStatus: "pending" })));
      setMessage(`已投递 ${queued} 个抽帧任务`);
    } catch (e) {
      setMessage(String(e));
    }
  }

  async function handlePlay(video: Video) {
    try {
      const result = await invoke<{ clickCount: number; lastPlayedAt: number }>("play_video", {
        videoId: video.id,
      });
      setVideos((prev) =>
        prev.map((v) =>
          v.id === video.id
            ? { ...v, clickCount: result.clickCount, lastPlayedAt: result.lastPlayedAt, isMissing: false }
            : v,
        ),
      );
    } catch (e) {
      setMessage(String(e));
      void refresh();
    }
  }

  async function handleScore(video: Video, delta: number) {
    const next = await invoke<number>("adjust_score", { videoId: video.id, delta });
    setVideos((prev) => prev.map((v) => (v.id === video.id ? { ...v, feedbackScore: next } : v)));
  }

  async function handleRemoveTag(video: Video, tagId: number) {
    await invoke("remove_tag", { videoIds: [video.id], tagId });
    await refresh();
  }

  // 失效文件重新定位：选择新文件后把记录指向它
  async function handleRelocate(video: Video) {
    const picked = await open({ multiple: false, directory: false });
    if (!picked) return;
    const newPath = Array.isArray(picked) ? picked[0] : picked;
    if (!newPath) return;
    try {
      await invoke("relocate_video", { videoId: video.id, newPath });
      setMessage(`已重新定位：${video.fileName}`);
      await refresh();
    } catch (e) {
      setMessage(String(e));
    }
  }

  async function handleRemove(video: Video) {
    const ok = await confirm(`确定移除「${video.fileName}」的记录？源文件不会被删除。`, {
      title: "移除记录",
      kind: "warning",
      okLabel: "移除",
      cancelLabel: "取消",
    });
    if (!ok) return;
    try {
      await invoke("remove_videos", { videoIds: [video.id] });
      setMessage(`已移除记录：${video.fileName}`);
      await refresh();
    } catch (e) {
      setMessage(String(e));
    }
  }

  async function handleBulkRemove() {
    if (selectedVideos.length === 0) return;
    const ok = await confirm(`确定移除选中的 ${selectedVideos.length} 条记录？源文件不会被删除。`, {
      title: "移除记录",
      kind: "warning",
      okLabel: "移除",
      cancelLabel: "取消",
    });
    if (!ok) return;
    try {
      await invoke("remove_videos", { videoIds: selectedVideos });
      setMessage(`已移除 ${selectedVideos.length} 条记录`);
      setSelectedVideos([]);
      await refresh();
    } catch (e) {
      setMessage(String(e));
    }
  }

  async function handleBulkTag(mode: "add" | "remove") {
    if (selectedVideos.length === 0 || !tagInput.trim()) return;
    // 支持中英文逗号、中英文顿号、中英文分号与空白作为分隔符
    const names = tagInput
      .split(/[,，、;；\s]+/)
      .map((s) => s.trim())
      .filter(Boolean);
    if (names.length === 0) return;
    if (mode === "add") {
      await invoke("add_tags", { videoIds: selectedVideos, tagNames: names });
    } else {
      const target = tags.filter((t) => names.includes(t.name));
      for (const tag of target) {
        await invoke("remove_tag", { videoIds: selectedVideos, tagId: tag.id });
      }
    }
    setTagInput("");
    setSelectedVideos([]);
    await refresh();
  }

  /* ---------------- 右键菜单与标签编辑 ---------------- */

  // 屏蔽 WebView 自带的右键菜单；输入框内保留原生菜单，否则没法粘贴
  useEffect(() => {
    function onContextMenu(event: MouseEvent) {
      const target = event.target as HTMLElement | null;
      if (target?.closest("input, textarea")) return;
      event.preventDefault();
    }
    document.addEventListener("contextmenu", onContextMenu);
    return () => document.removeEventListener("contextmenu", onContextMenu);
  }, []);

  // 气泡紧贴 + 按钮那一行的下沿，避免写死像素在字体变化时错位
  useLayoutEffect(() => {
    if (!newTagOpen) return;
    const head = tagHeadRef.current;
    const sidebar = head?.closest(".sidebar");
    if (!head || !sidebar) return;
    const headRect = head.getBoundingClientRect();
    const sidebarRect = sidebar.getBoundingClientRect();
    // 气泡上沿对齐行底边；箭头自身向上探出 5px，最终落在 + 按钮下方 5px 处
    setPopoverTop(headRect.bottom - sidebarRect.top);
  }, [newTagOpen]);

  // 新建标签浮层：左键或右键点到浮层以外的地方都关闭
  useEffect(() => {
    if (!newTagOpen) return;
    function onOutside(event: MouseEvent) {
      const target = event.target as HTMLElement | null;
      if (target?.closest(".tag-new-popover") || target?.closest(".tag-add")) return;
      setNewTagOpen(false);
      setNewTagName("");
    }
    window.addEventListener("mousedown", onOutside);
    window.addEventListener("contextmenu", onOutside, true);
    return () => {
      window.removeEventListener("mousedown", onOutside);
      window.removeEventListener("contextmenu", onOutside, true);
    };
  }, [newTagOpen]);

  async function copyText(text: string, label: string) {
    try {
      await writeText(text);
      setMessage(`已复制${label}`);
    } catch (e) {
      setMessage(`复制失败：${e}`);
    }
  }

  async function handleRenameDisplay(video: Video, name: string) {
    try {
      await invoke("rename_display_name", { videoId: video.id, name });
      setMessage(name.trim() ? `已改名为「${name.trim()}」` : "已恢复原始文件名");
      await refresh();
    } catch (e) {
      setMessage(String(e));
    }
  }

  async function handleCreateTag() {
    const name = newTagName.trim();
    if (!name) return;
    try {
      await invoke("create_tag", { name });
      setNewTagName("");
      setNewTagOpen(false);
      setMessage(`已新建标签「${name}」`);
      await refresh();
    } catch (e) {
      setMessage(String(e));
    }
  }

  async function handleRenameTag(tagId: number, name: string) {
    const trimmed = name.trim();
    if (!trimmed) {
      setEditingTagId(null);
      return;
    }
    try {
      await invoke("rename_tag", { id: tagId, name: trimmed });
      setEditingTagId(null);
      await refresh();
    } catch (e) {
      setMessage(String(e));
    }
  }

  async function handleDeleteTag(tag: Tag) {
    const ok = await confirm(
      `确定删除标签「${tag.name}」？将从 ${tag.videoCount} 个视频上移除该标签。`,
      { title: "删除标签", kind: "warning", okLabel: "删除", cancelLabel: "取消" },
    );
    if (!ok) return;
    try {
      await invoke("delete_tag", { id: tag.id });
      setSelectedTags((prev) => prev.filter((id) => id !== tag.id));
      setMessage(`已删除标签「${tag.name}」`);
      await refresh();
    } catch (e) {
      setMessage(String(e));
    }
  }

  async function handleMergeTag(source: Tag, targetId: number) {
    const target = tags.find((t) => t.id === targetId);
    try {
      await invoke("merge_tags", { sourceId: source.id, targetId });
      setMergeSource(null);
      setSelectedTags((prev) => prev.filter((id) => id !== source.id));
      setMessage(`已将「${source.name}」合并到「${target?.name ?? "目标标签"}」`);
      await refresh();
    } catch (e) {
      setMessage(String(e));
    }
  }

  /** 视频卡片的右键菜单 */
  function openCardMenu(video: Video, event: ReactMouseEvent) {
    event.preventDefault();
    event.stopPropagation();
    const display = video.displayName ?? video.fileName;

    const items: MenuItem[] = [
      { type: "item", label: "打开文件", onClick: () => void handlePlay(video) },
      {
        type: "item",
        label: "打开所在文件夹",
        onClick: () =>
          void invoke("reveal_in_explorer", { videoId: video.id }).catch((e) => setMessage(String(e))),
      },
      { type: "separator" },
      { type: "item", label: "重命名显示名称…", onClick: () => setRenameTarget(video) },
      {
        type: "submenu",
        label: "添加到标签",
        disabled: tags.length === 0,
        items: tags.map((tag) => ({
          type: "item" as const,
          label: tag.name,
          disabled: video.tags.some((t) => t.id === tag.id),
          onClick: () => void assignTagByDrag(video.id, display, tag.id),
        })),
      },
      ...(selectedTags.length > 0
        ? [
            {
              type: "item" as const,
              label: "从当前筛选标签移除",
              onClick: () =>
                void (async () => {
                  for (const tagId of selectedTags) {
                    await invoke("remove_tag", { videoIds: [video.id], tagId });
                  }
                  await refresh();
                })(),
            },
          ]
        : []),
      { type: "separator" },
      {
        type: "item",
        label: "重建此视频预览",
        disabled: video.isMissing,
        onClick: () =>
          void invoke("start_previews", { videoIds: [video.id] }).then(() => {
            setVideos((prev) =>
              prev.map((v) => (v.id === video.id ? { ...v, previewStatus: "pending" } : v)),
            );
            setMessage(`已投递「${display}」的抽帧任务`);
          }),
      },
      {
        type: "item",
        label: video.isMissing ? "重新定位文件…" : "重新绑定文件…",
        onClick: () => void handleRelocate(video),
      },
      { type: "item", label: "移除记录", danger: true, onClick: () => void handleRemove(video) },
      { type: "separator" },
      { type: "item", label: "复制文件路径", onClick: () => void copyText(video.filePath, "文件路径") },
      { type: "item", label: "复制文件名", onClick: () => void copyText(video.fileName, "文件名") },
      {
        type: "item",
        label: "复制视频信息",
        onClick: () =>
          void copyText(
            `${display}\n${video.filePath}\n时长 ${video.durationSec ?? 0} 秒 / 大小 ${video.fileSize} 字节`,
            "视频信息",
          ),
      },
    ];
    setMenu({ x: event.clientX, y: event.clientY, items });
  }

  /** 内容空白区右键 */
  function openContentMenu(event: ReactMouseEvent) {
    event.preventDefault();
    const items: MenuItem[] = [
      { type: "item", label: "刷新列表", onClick: () => void refresh() },
      { type: "item", label: "导入视频…", onClick: () => void handleImport() },
      { type: "separator" },
      {
        type: "item",
        label: "全选",
        disabled: videos.length === 0,
        onClick: () => setSelectedVideos(videos.map((v) => v.id)),
      },
      {
        type: "item",
        label: "取消选择",
        disabled: selectedVideos.length === 0,
        onClick: () => setSelectedVideos([]),
      },
      { type: "separator" },
      {
        type: "submenu",
        label: "排序方式",
        items: SORT_OPTIONS.map((option) => ({
          type: "item" as const,
          label: sort === option.value ? `${option.label}  ✓` : option.label,
          onClick: () => setSort(option.value),
        })),
      },
    ];
    setMenu({ x: event.clientX, y: event.clientY, items });
  }

  /** 标签行右键 */
  function openTagMenu(tag: Tag, event: ReactMouseEvent) {
    event.preventDefault();
    event.stopPropagation();
    const items: MenuItem[] = [
      {
        type: "item",
        label: selectedTags.includes(tag.id) ? "移出筛选" : "筛选此标签",
        onClick: () => toggleTagFilter(tag.id),
      },
      {
        type: "item",
        label: "重命名…",
        onClick: () => {
          setEditingTagId(tag.id);
          setEditingTagName(tag.name);
        },
      },
      { type: "separator" },
      {
        type: "item",
        label: "合并到…",
        disabled: tags.length < 2,
        onClick: () => setMergeSource(tag),
      },
      { type: "item", label: "删除", danger: true, onClick: () => void handleDeleteTag(tag) },
      { type: "separator" },
      { type: "item", label: "复制标签名", onClick: () => void copyText(tag.name, "标签名") },
      { type: "item", label: "新建标签…", onClick: () => setNewTagOpen(true) },
    ];
    setMenu({ x: event.clientX, y: event.clientY, items });
  }

  /** 标签栏空白区右键 */
  function openSidebarMenu(event: ReactMouseEvent) {
    event.preventDefault();
    const items: MenuItem[] = [
      { type: "item", label: "新建标签…", onClick: () => setNewTagOpen(true) },
      { type: "separator" },
      {
        type: "item",
        label: "清除标签筛选",
        disabled: selectedTags.length === 0,
        onClick: () => setSelectedTags([]),
      },
    ];
    setMenu({ x: event.clientX, y: event.clientY, items });
  }

  function toggleTagFilter(id: number) {
    setSelectedTags((prev) => (prev.includes(id) ? prev.filter((t) => t !== id) : [...prev, id]));
  }

  function toggleVideoSelection(id: number) {
    // 拖拽结束后的那次 click 不应切换选中状态
    if (suppressClickRef.current) return;
    setSelectedVideos((prev) => (prev.includes(id) ? prev.filter((v) => v !== id) : [...prev, id]));
  }

  /** 记录拖拽起点，移动超过阈值后才进入拖拽模式 */
  function handleCardMouseDown(video: Video, event: ReactMouseEvent) {
    if (event.button !== 0) return;
    if ((event.target as HTMLElement).closest("button")) return;
    dragRef.current = {
      id: video.id,
      name: video.fileName,
      x: event.clientX,
      y: event.clientY,
      moved: false,
    };
  }

  /** 把视频拖到某个标签上完成打标 */
  async function assignTagByDrag(videoId: number, videoName: string, tagId: number) {
    const tag = tags.find((t) => t.id === tagId);
    if (!tag) return;
    try {
      await invoke("add_tags", { videoIds: [videoId], tagNames: [tag.name] });
      setMessage(`已给「${videoName}」添加标签「${tag.name}」`);
      await refresh();
    } catch (e) {
      setMessage(String(e));
    }
  }

  return (
    <div className={`app ${dragGhost ? "drag-active" : ""}`}>
      <header className="toolbar">
        <button className="primary" onClick={() => void handleImport()}>
          导入视频
        </button>
        <input
          ref={searchRef}
          className="search"
          placeholder="搜索文件名或标签（Ctrl+F）"
          value={keyword}
          onChange={(e) => setKeyword(e.currentTarget.value)}
        />
        <select value={status} onChange={(e) => setStatus(e.currentTarget.value)}>
          {STATUS_OPTIONS.map((o) => (
            <option key={o.value} value={o.value}>
              {o.label}
            </option>
          ))}
        </select>
        <select value={sort} onChange={(e) => setSort(e.currentTarget.value)}>
          {SORT_OPTIONS.map((o) => (
            <option key={o.value} value={o.value}>
              {o.label}
            </option>
          ))}
        </select>
        <div className="toolbar-actions">
          <button
            className={`icon-action ${loading ? "spinning" : ""}`}
            title="刷新"
            onClick={() => void refresh()}
            disabled={loading}
          >
            <svg viewBox="0 0 24 24" width="17" height="17" fill="currentColor" aria-hidden="true">
              <path d="M17.65 6.35A7.96 7.96 0 0 0 12 4a8 8 0 1 0 7.73 10h-2.08A6 6 0 1 1 12 6c1.66 0 3.14.69 4.22 1.78L13 11h7V4l-2.35 2.35z" />
            </svg>
          </button>
          <button className="icon-action" title="设置" onClick={() => setSettingsOpen(true)}>
            <svg viewBox="0 0 24 24" width="17" height="17" fill="currentColor" aria-hidden="true">
              <path d="M19.14 12.94c.04-.3.06-.61.06-.94s-.02-.64-.07-.94l2.03-1.58a.5.5 0 0 0 .12-.62l-1.92-3.32a.5.5 0 0 0-.61-.22l-2.39.96a7.03 7.03 0 0 0-1.62-.94l-.36-2.54a.5.5 0 0 0-.5-.42h-3.84a.5.5 0 0 0-.5.42l-.36 2.54c-.59.24-1.13.56-1.62.94l-2.39-.96a.5.5 0 0 0-.61.22L2.74 8.87a.5.5 0 0 0 .12.62l2.03 1.58c-.05.3-.07.62-.07.94s.02.64.07.94l-2.03 1.58a.5.5 0 0 0-.12.62l1.92 3.32c.13.22.39.31.61.22l2.39-.96c.5.38 1.03.7 1.62.94l.36 2.54c.05.24.25.42.5.42h3.84c.25 0 .45-.18.5-.42l.36-2.54c.59-.24 1.13-.56 1.62-.94l2.39.96c.22.09.48 0 .61-.22l1.92-3.32a.5.5 0 0 0-.12-.62l-2.03-1.58zM12 15.6A3.6 3.6 0 1 1 12 8.4a3.6 3.6 0 0 1 0 7.2z" />
            </svg>
          </button>
        </div>
      </header>

      <div className="body">
        <aside className="sidebar" onContextMenu={openSidebarMenu}>
          <input
            className="tag-search"
            placeholder="筛选标签名称"
            value={tagKeyword}
            onChange={(e) => setTagKeyword(e.currentTarget.value)}
          />

          <div className="sidebar-head" ref={tagHeadRef}>
            <div className="match-mode" title="多选标签的筛选逻辑">
              <button className={tagMatchAll ? "" : "active"} onClick={() => setTagMatchAll(false)}>
                任意标签
              </button>
              <button className={tagMatchAll ? "active" : ""} onClick={() => setTagMatchAll(true)}>
                全部标签
              </button>
            </div>
            <button className="tag-add" title="新建标签" onClick={() => setNewTagOpen(true)}>
              <svg
                viewBox="0 0 24 24"
                width="14"
                height="14"
                fill="none"
                stroke="currentColor"
                strokeWidth="2.6"
                strokeLinecap="round"
                aria-hidden="true"
              >
                <line x1="12" y1="5" x2="12" y2="19" />
                <line x1="5" y1="12" x2="19" y2="12" />
              </svg>
            </button>
          </div>

          {newTagOpen && (
            <div className="tag-new-popover" style={{ top: popoverTop }}>
              <input
                autoFocus
                placeholder="新标签名，回车创建"
                value={newTagName}
                onChange={(e) => setNewTagName(e.currentTarget.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    void handleCreateTag();
                  }
                  if (e.key === "Escape") {
                    e.preventDefault();
                    e.stopPropagation();
                    setNewTagOpen(false);
                    setNewTagName("");
                  }
                }}
              />
            </div>
          )}

          <button
            className={`tag-row ${selectedTags.length === 0 ? "active" : ""}`}
            onClick={() => setSelectedTags([])}
          >
            <span>全部</span>
            <span className="count">{totalVideos}</span>
          </button>

          {filteredTags.map((tag) =>
            editingTagId === tag.id ? (
              <div key={tag.id} className="tag-row editing">
                <input
                  autoFocus
                  value={editingTagName}
                  onChange={(e) => setEditingTagName(e.currentTarget.value)}
                  onClick={(e) => e.stopPropagation()}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") {
                      e.preventDefault();
                      void handleRenameTag(tag.id, editingTagName);
                    }
                    if (e.key === "Escape") {
                      e.preventDefault();
                      e.stopPropagation();
                      setEditingTagId(null);
                    }
                  }}
                />
              </div>
            ) : (
              <button
                key={tag.id}
                className={`tag-row ${selectedTags.includes(tag.id) ? "active" : ""} ${
                  dropTagId === tag.id ? "drop-target" : ""
                }`}
                onClick={() => toggleTagFilter(tag.id)}
                onContextMenu={(e) => openTagMenu(tag, e)}
                onMouseEnter={() => {
                  if (!dragRef.current?.moved) return;
                  dropTagRef.current = tag.id;
                  setDropTagId(tag.id);
                }}
                onMouseLeave={() => {
                  if (dropTagRef.current === tag.id) {
                    dropTagRef.current = null;
                    setDropTagId(null);
                  }
                }}
              >
                <span>{tag.name}</span>
                <span className="count">{tag.videoCount}</span>
              </button>
            ),
          )}

          {filteredTags.length === 0 && tagKeyword.trim() !== "" && (
            <p className="tag-empty">没有匹配的标签</p>
          )}
        </aside>

        <main
          className={`content ${dragging ? "dragging" : ""}`}
          onContextMenu={openContentMenu}
        >
          {selectedVideos.length > 0 && (
            <div className="bulk-bar">
              <span>已选 {selectedVideos.length} 个</span>
              <input
                placeholder="标签名，用逗号、顿号或分号分隔，回车确认"
                value={tagInput}
                onChange={(e) => setTagInput(e.currentTarget.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    void handleBulkTag("add");
                  }
                }}
              />
              <button onClick={() => void handleBulkTag("add")}>批量打标</button>
              <button onClick={() => void handleBulkTag("remove")}>批量去标</button>
              <button className="danger" onClick={() => void handleBulkRemove()}>
                移除记录
              </button>
              <button onClick={() => setSelectedVideos([])}>取消选择</button>
            </div>
          )}

          {videos.length === 0 ? (
            <div className="empty">
              <p>还没有视频</p>
              <p className="hint">点击「导入视频」选择文件，或直接把视频/文件夹拖到这里</p>
            </div>
          ) : (
            <div className="grid">
              {videos.map((video) => (
                <VideoCard
                  key={video.id}
                  video={video}
                  selected={selectedVideos.includes(video.id)}
                  onToggleSelect={toggleVideoSelection}
                  onPlay={handlePlay}
                  onScore={handleScore}
                  onRemoveTag={handleRemoveTag}
                  onRelocate={handleRelocate}
                  onRemove={handleRemove}
                  onCardMouseDown={handleCardMouseDown}
                  onContextMenu={openCardMenu}
                />
              ))}
            </div>
          )}
        </main>
      </div>

      {menu && <ContextMenu state={menu} onClose={() => setMenu(null)} />}

      {renameTarget && (
        <PromptDialog
          title="重命名显示名称"
          label={renameTarget.fileName}
          defaultValue={renameTarget.displayName ?? ""}
          placeholder="留空则显示原始文件名"
          onSubmit={(value) => {
            void handleRenameDisplay(renameTarget, value);
            setRenameTarget(null);
          }}
          onClose={() => setRenameTarget(null)}
        />
      )}

      {mergeSource && (
        <MergeDialog
          source={mergeSource}
          tags={tags}
          onConfirm={(targetId) => void handleMergeTag(mergeSource, targetId)}
          onClose={() => setMergeSource(null)}
        />
      )}

      {settingsOpen && (
        <SettingsPanel
          onClose={() => setSettingsOpen(false)}
          onSaved={(msg) => {
            setMessage(msg);
            void refresh();
          }}
          onRebuildPreviews={handleRebuildPreviews}
        />
      )}

      {dragGhost && (
        <div className="drag-ghost" style={{ left: dragGhost.x, top: dragGhost.y }}>
          {dragGhost.name}
        </div>
      )}

      {message && (
        <footer className="statusbar" onClick={() => setMessage("")}>
          {message}
        </footer>
      )}
    </div>
  );
}

export default App;
