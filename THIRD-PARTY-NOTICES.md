# 第三方组件声明

本项目自身代码以 [MIT License](LICENSE) 发布。分发包内包含以下第三方程序，它们适用各自的许可证。

## FFmpeg 9.1

`tools/ffmpeg.exe` 与 `tools/ffprobe.exe` 由本项目从 FFmpeg 官方源码编译，用于视频抽帧与时长探测。

| 项 | 内容 |
|---|---|
| 上游项目 | https://ffmpeg.org |
| 版本 | 9.1 |
| 源码下载 | https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz |
| 许可证 | GNU Lesser General Public License v2.1 or later |
| 许可证全文 | [docs/licenses/LGPL-2.1.txt](docs/licenses/LGPL-2.1.txt) |
| 构建脚本 | [tools/build-ffmpeg.sh](tools/build-ffmpeg.sh) |
| 是否修改源码 | 否。仅调整 configure 编译参数，未改动任何源文件 |

### 编译参数说明

为控制分发包体积，本项目使用裁剪后的编译配置，只保留抽帧与时长探测所需的组件：

- **解码器**：h264、hevc、vp8、vp9、av1、mpeg2video、mpeg4、msmpeg4v2/v3、wmv1/2/3、vc1、flv、theora、prores、mjpeg、h263、rv30、rv40、dvvideo、rawvideo
- **解封装**：mov、matroska、avi、flv、mpegts、mpegps、asf、rm、ogg、image2
- **滤镜**：scale、crop、format、transpose
- **编码/封装**：mjpeg、image2
- 静态链接，无外部 DLL 依赖；启用 nasm 汇编优化

完整参数见 `tools/build-ffmpeg.sh`。

### LGPL 合规说明

LGPL v2.1 允许以独立可执行文件的形式随其他程序分发，前提是：

1. 附带许可证全文 —— 见 `docs/licenses/LGPL-2.1.txt`
2. 说明如何获取对应源码 —— 见上表「源码下载」，版本号明确
3. 说明如何重新构建 —— 见 `tools/build-ffmpeg.sh`，在 MSYS2 MINGW64 环境中执行即可复现

如果需要使用不同版本或不同编译参数的 FFmpeg，按上述脚本修改 `--enable-decoder` / `--enable-demuxer` 列表后重新编译，替换 `tools/` 下的两个文件即可。

### 分发可执行文件时

GitHub Releases 中提供的压缩包内含 `ffmpeg.exe` 与 `ffprobe.exe`，同样适用上述条款。下载该压缩包即表示你已知悉其中包含 LGPL 授权的组件。
