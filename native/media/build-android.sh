#!/usr/bin/env bash
set -euo pipefail
# FFmpeg n7.1.3; immutable upstream commit, LGPL-only configuration.
revision=f46e514491172d15bd74b4abb1814cd2f05a763e
root=$(pwd)
work="$root/.media-build"
mkdir -p "$work/source"
if [[ ! -f "$work/source/configure" ]]; then
  curl --fail --location --retry 3 "https://github.com/FFmpeg/FFmpeg/archive/$revision.tar.gz" | tar xz --strip-components=1 -C "$work/source"
fi
ndk="$ANDROID_HOME/ndk/28.2.13676358"
toolchain="$ndk/toolchains/llvm/prebuilt/linux-x86_64"
for abi in arm64-v8a x86_64; do
  if [[ $abi == arm64-v8a ]]; then arch=aarch64; triple=aarch64-linux-android; else arch=x86_64; triple=x86_64-linux-android; fi
  prefix="$work/$abi/install"
  mkdir -p "$work/$abi/build"
  if [[ ! -f "$prefix/lib/libavcodec.so" ]]; then
  pushd "$work/$abi/build"
  "$work/source/configure" --prefix="$prefix" --target-os=android --arch="$arch" --enable-cross-compile \
    --cc="$toolchain/bin/${triple}26-clang" --cxx="$toolchain/bin/${triple}26-clang++" \
    --ar="$toolchain/bin/llvm-ar" --ranlib="$toolchain/bin/llvm-ranlib" --strip="$toolchain/bin/llvm-strip" \
    --sysroot="$toolchain/sysroot" --enable-shared --disable-static --disable-programs --disable-doc \
    --disable-debug --disable-autodetect --disable-network --disable-gpl --disable-nonfree \
    --disable-avdevice --disable-avfilter --disable-postproc --disable-x86asm \
    --disable-protocols --enable-protocol=file --extra-ldflags='-Wl,-z,max-page-size=16384'
  make -j"$(nproc)"
  make install
  popd
  fi
  dest="$root/core/nativebridge/src/main/jniLibs/$abi"
  mkdir -p "$dest"
  cp -L "$prefix"/lib/*.so "$dest/"
  "$toolchain/bin/${triple}26-clang++" -std=c++17 -O2 -fPIC -shared -static-libstdc++ \
    -Wl,-z,max-page-size=16384 -Wl,--no-undefined \
    -I"$prefix/include" "$root/native/media/media_jni.cpp" -L"$prefix/lib" \
    -lavformat -lavcodec -lavutil -lswresample -lswscale -o "$dest/libhori_media.so"
  "$toolchain/bin/llvm-readelf" -d "$dest/libhori_media.so"
  "$toolchain/bin/llvm-readelf" -l "$dest/libhori_media.so" | grep LOAD
  mkdir -p "$root/media-relink/$abi"
  cp "$work/$abi/build/config.h" "$work/$abi/build/ffbuild/config.mak" "$root/media-relink/$abi/"
done
assets="$root/core/nativebridge/src/main/assets/licenses/ffmpeg"
mkdir -p "$assets"
cp "$work/source/COPYING.LGPLv2.1" "$work/source/COPYING.LGPLv3" "$work/source/LICENSE.md" "$assets/"
printf 'FFmpeg n7.1.3\nSource revision: %s\nSource: https://github.com/FFmpeg/FFmpeg/tree/%s\nBuild recipe: native/media/build-android.sh\nShared libraries, GPL/nonfree disabled.\n' "$revision" "$revision" > "$assets/NOTICE.txt"
cp "$root/native/media/build-android.sh" "$root/native/media/media_jni.cpp" "$root/media-relink/"
cp "$work/source/COPYING.LGPLv2.1" "$root/media-relink/"
tar czf "$root/media-relink/ffmpeg-source.tar.gz" -C "$work" source
