#!/bin/bash
# O FFmpeg só com o que abre vídeos: nada que grave, nada de rede, nenhum programa junto.
# Uso, no bash do MSYS2 com o compilador do Visual Studio à mão: ffmpeg.sh <pasta do vcpkg> <saída>
set -euo pipefail
VERSION=9.0.3
DIGEST=ca9648b3add91f598ae8fecdddc18d8e58adc210efff22fd14a3ed39664aa7da
PARTS=$(cygpath -m "$1"); OUT=$(cygpath -m "$2")

curl -fsSL --retry 5 -o ffmpeg.tar.xz "https://ffmpeg.org/releases/ffmpeg-$VERSION.tar.xz"
echo "$DIGEST *ffmpeg.tar.xz" | sha256sum -c -
rm -rf "ffmpeg-$VERSION"; tar xf ffmpeg.tar.xz; cd "ffmpeg-$VERSION"

# O `link` do MSYS2 é outro programa.
export PATH="$(dirname "$(command -v cl)"):$PATH"
export PKG_CONFIG_PATH="$(cygpath -u "$PARTS")/lib/pkgconfig"

VIDEO=h264,hevc,libdav1d,vp8,vp9,mpeg4,msmpeg4v1,msmpeg4v2,msmpeg4v3,mpeg1video,mpeg2video,h263,wmv1,wmv2,wmv3,vc1,mjpeg,theora
AUDIO=aac,aac_latm,ac3,eac3,mp1float,mp2float,mp3float,opus,vorbis,flac,alac,dca,truehd,mlp,wmav1,wmav2,wmapro,amrnb,amrwb
AUDIO=$AUDIO,pcm_s16le,pcm_s16be,pcm_s24le,pcm_s24be,pcm_s32le,pcm_f32le,pcm_u8,pcm_alaw,pcm_mulaw,adpcm_ms,adpcm_ima_wav
WORDS=ass,ssa,subrip,srt,webvtt,movtext,text,pgssub,dvdsub
./configure --toolchain=msvc --arch=x86_64 --target-os=win64 --prefix="$OUT" \
  --enable-static --disable-shared --disable-debug --disable-doc --disable-programs --disable-network \
  --disable-autodetect --disable-avdevice --disable-avfilter --disable-everything \
  --enable-libdav1d --enable-zlib --pkg-config=pkg-config --pkg-config-flags=--static \
  --enable-demuxer=matroska,mov,avi,asf \
  --enable-decoder=$VIDEO,$AUDIO,$WORDS \
  --enable-parser=h264,hevc,av1,vp8,vp9,mpeg4video,mpegvideo,h263,vc1,mjpeg,aac,aac_latm,ac3,mpegaudio,opus,vorbis,flac,dca,mlp,dvdsub \
  --extra-cflags="-MT -I$PARTS/include" --extra-ldflags="-LIBPATH:$PARTS/lib" \
  || { tail -60 ffbuild/config.log; exit 1; }
grep -E "^#define (CONFIG_GPL|CONFIG_NONFREE|CONFIG_VERSION3|HAVE_X86ASM) " config.h config_components.h || true
grep -q "^#define CONFIG_GPL 0" config.h && grep -q "^#define CONFIG_NONFREE 0" config.h
grep -q "^#define HAVE_X86ASM 1" config.h
make -j"$(nproc)" > make.log 2>&1 || { grep -iE "error" make.log | head -40; tail -20 make.log; exit 1; }
make install > /dev/null
mkdir -p "$OUT/licenses"; cp COPYING.LGPLv2.1 "$OUT/licenses/FFmpeg.txt"; cp ffbuild/config.mak "$OUT/licenses/FFmpeg-config.txt"
