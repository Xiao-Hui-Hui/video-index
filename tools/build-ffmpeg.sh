#!/bin/bash
export PATH=/mingw64/bin:/usr/bin:$PATH

WORK=/d/temp/sh/video-index
VER=9.1
SRC=$WORK/ffmpeg-$VER

echo "=== 恢复官方源并安装 nasm ==="
for f in /etc/pacman.d/mirrorlist.*; do
  sed -i 's|https://mirrors.tuna.tsinghua.edu.cn/msys2/|https://mirror.msys2.org/|g' "$f" 2>/dev/null
done
if ! command -v nasm >/dev/null 2>&1; then
  pacman -Syy --noconfirm >/dev/null 2>&1
  pacman -S --noconfirm --needed nasm 2>&1 | tail -3
fi

if command -v nasm >/dev/null 2>&1; then
  echo "nasm: $(nasm -v)"
  X86ASM_OPT=""
else
  echo "nasm 仍不可用，退化为 --disable-x86asm"
  X86ASM_OPT="--disable-x86asm"
fi

cd "$WORK"
if [ ! -f ffmpeg-$VER.tar.xz ]; then
  echo "=== 下载源码 ==="
  curl -sS -L --retry 2 --max-time 600 -o ffmpeg-$VER.tar.xz "https://ffmpeg.org/releases/ffmpeg-$VER.tar.xz"
fi
if [ ! -d "$SRC" ]; then
  echo "=== 解压 ==="
  tar xf ffmpeg-$VER.tar.xz
fi

cd "$SRC"
echo "=== 清理上次构建 ==="
make distclean >/dev/null 2>&1 || true

echo "=== configure（精简 + 静态链接）==="
./configure \
  --prefix=$WORK/ffmpeg-out \
  --target-os=mingw32 \
  --arch=x86_64 \
  --disable-everything \
  --disable-doc \
  --disable-htmlpages \
  --disable-manpages \
  --disable-podpages \
  --disable-txtpages \
  --disable-network \
  --disable-autodetect \
  --disable-debug \
  --disable-iconv \
  --disable-sdl2 \
  --enable-small \
  --enable-static \
  --disable-shared \
  --enable-ffmpeg \
  --enable-ffprobe \
  --enable-swscale \
  --extra-ldflags="-static -static-libgcc" \
  --enable-protocol=file,pipe \
  --enable-demuxer=mov,matroska,avi,flv,mpegts,mpegps,asf,rm,ogg,image2 \
  --enable-decoder=h264,hevc,vp8,vp9,av1,mpeg2video,mpeg4,msmpeg4v2,msmpeg4v3,wmv1,wmv2,wmv3,vc1,flv,theora,prores,mjpeg,h263,rv30,rv40,dvvideo,rawvideo,png \
  --enable-parser=h264,hevc,vp9,av1,mpeg4video,mpegvideo,vc1,h263,mjpeg \
  --enable-bsf=h264_mp4toannexb,hevc_mp4toannexb,extract_extradata \
  --enable-muxer=image2,image2pipe,mjpeg \
  --enable-encoder=mjpeg \
  --enable-filter=scale,crop,format,transpose \
  $X86ASM_OPT

echo "=== 编译 ==="
make -j"$(nproc)"
make install

echo ""
echo "=== 产物 ==="
ls -lh "$WORK/ffmpeg-out/bin/" 2>/dev/null || true
echo "BUILD_OK"
