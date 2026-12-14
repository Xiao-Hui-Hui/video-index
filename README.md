# VideoIndex

本地视频库管理工具：给硬盘里的视频打标签、记下喜欢和不喜欢、快速找回想看的那一个。

基于 Tauri 2 + React + TypeScript + SQLite，**免安装绿色版**，解压即用，不写注册表，数据随程序走。

## 下载与使用

1. 从 [Releases](https://github.com/Xiao-Hui-Hui/video-index/releases/latest) 下载 `VideoIndex-<版本>.zip`
2. 解压到任意目录（比如 `D:\Apps\VideoIndex`）
3. 双击 `VideoIndex.exe`

首次运行会在 exe 同级自动创建 `data/` 目录存放数据库、设置与缩略图缓存。整个文件夹可以随时复制到别的磁盘或 U 盘，数据跟着走。

**系统要求**：Windows 10（1809 及以上）或 Windows 11，需要 WebView2 Runtime。Win11 和较新的 Win10 已自带；若启动失败，从 [微软官网](https://developer.microsoft.com/microsoft-edge/webview2/) 安装 Evergreen Runtime。

## 界面预览

**主界面** —— 左侧标签栏，右侧卡片网格。每张卡片显示代表帧、时长、大小、点击次数，鼠标悬停 300ms 后在卡片内轮播 8 帧画面。

![主界面](docs/screenshots/index02.png)

**设置页** —— 抽帧开关、缓存上限与清理、推荐权重的 10 个系数都可调。

![设置](docs/screenshots/setting01.png)

**首次打开** —— 列表为空时会提示导入方式，支持点击按钮选文件，也可以直接把视频或文件夹拖进窗口。

![空状态](docs/screenshots/index01.png)

## 功能

- **导入**：文件多选、拖拽文件夹、递归扫描，按规范化路径去重（同一文件大小写不同也能识别）
- **标签**：自定义标签，多标签筛选（任意标签 / 全部标签），标签栏实时计数
- **反馈**：点赞 / 点踩累计分，自动统计点击次数
- **推荐**：自身交互分（赞踩对数平滑 + 点击）+ 标签偏好匹配分，10 个权重系数可在设置页调整
- **预览**：后台异步抽帧，鼠标悬停 300ms 后在卡片上轮播 8 帧画面
- **播放**：调用系统默认播放器打开，同时累加点击次数
- **失效处理**：扫描路径有效性、标记失效、重新绑定到新位置、移除记录
- **右键菜单**：卡片、内容区、标签栏都有独立菜单，支持批量选择与快捷打标签

## 系统要求

| 项 | 要求 |
|---|---|
| 操作系统 | Windows 10 1809+ / Windows 11 |
| WebView2 Runtime | 必需（系统自带或手动安装） |
| 磁盘空间 | 约 20 MB（程序）+ 缓存（默认上限 2 GB，可在设置中调整） |

## 开发

```bash
npm install
npm run tauri dev
```

前端运行在 `http://localhost:1420`，Rust 端支持热重载。

需要 Rust 工具链（MSVC target）+ Node 18+ + MSVC 生成工具。

## 测试

```bash
cd src-tauri
cargo test
```

覆盖推荐公式、查询过滤、标签聚合、设置解析、子进程超时等 25 个用例。

## 打包（维护者）

仓库不包含 ffmpeg 二进制，首次打包前需要先按上一节编译出 `tools/ffmpeg.exe` 与 `tools/ffprobe.exe`。

然后执行发布脚本：

```powershell
powershell -ExecutionPolicy Bypass -File scripts\release.ps1
```

它做三件事：`tauri build --no-bundle` → 组装 `dist-portable\VideoIndex`（exe + tools）→ 压缩为 `dist-portable\VideoIndex-<version>.zip`。

- 加 `-SkipBuild` 可跳过编译，只重新组装与打包
- `dist-portable\VideoIndex\data\` 会被保留，方便继续用同一个目录测试
- zip 从临时目录构建，**永远不包含 `data\`**
- 检测到程序正在运行时会中止并提示先关闭

发布到 GitHub：

```powershell
gh release create v0.1.0 dist-portable\VideoIndex-0.1.0.zip --title "VideoIndex v0.1.0" --notes "发行说明"
```

### 分发包结构

```
VideoIndex/
├─ VideoIndex.exe     # 主程序（由 video-index.exe 改名）
├─ tools/
│  ├─ ffmpeg.exe      # 抽帧与时长探测（自编译精简版，约 6 MB）
│  └─ ffprobe.exe
└─ data/              # 首次运行自动创建
   ├─ video-index.db  # SQLite 库
   ├─ settings.json   # 用户设置
   └─ previews/       # 抽帧缓存
```

程序数据全部落在可执行文件同级的 `data/` 下，整体拷贝即可迁移，不写注册表。完整分发体积约 **18 MB**。

### 关于 ffmpeg

`tools/` 下的两个 exe 是为本项目裁剪编译的 FFmpeg 9.1，只保留抽帧与探测时长所需组件：

- **解码器**：h264、hevc、vp8、vp9、av1、mpeg2video、mpeg4、msmpeg4v2/v3、wmv1/2/3、vc1、flv、theora、prores、mjpeg、h263、rv30、rv40、dvvideo
- **解封装**：mp4/mov、mkv/webm、avi、flv、mpegts、mpegps、asf、rm、ogg
- **滤镜**：scale、crop、format、transpose
- **输出**：mjpeg / image2
- 静态链接，无运行时 DLL 依赖；启用 nasm 汇编优化

重新编译：在 MSYS2 MINGW64 环境执行 `bash tools/build-ffmpeg.sh`，需要 gcc 与 nasm。修改支持的格式时同步调整脚本里的 `--enable-decoder` / `--enable-demuxer` 列表。

FFmpeg 以 LGPL v2.1+ 授权，相关声明见 [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)。仓库不包含这两个二进制，需自行编译后放入 `tools/`。

## 目录结构

```
src/                  React 前端
  ├─ App.tsx          主界面与业务编排
  ├─ VideoCard.tsx    视频卡片与悬停轮播
  ├─ SettingsPanel.tsx 设置面板
  ├─ ContextMenu.tsx  通用右键菜单
  ├─ PromptDialog.tsx 文本输入弹窗
  └─ MergeDialog.tsx  标签合并弹窗
src-tauri/src/
  ├─ db.rs            SQLite 连接与建表
  ├─ commands.rs      IPC 命令
  ├─ recommend.rs     推荐打分公式（纯函数 + 单测）
  ├─ preview.rs       抽帧队列与缓存
  ├─ settings.rs      设置读写
  ├─ models.rs        传输结构体
  └─ paths.rs         路径规范化与工具探测
docs/                 需求文档与许可证
tools/                随包分发的 ffmpeg（不入库）
```

## 许可证

本项目代码以 [MIT License](LICENSE) 发布。分发包内含 FFmpeg 二进制，其许可证与源码获取方式见 [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)。
