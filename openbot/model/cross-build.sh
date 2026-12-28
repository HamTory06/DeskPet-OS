#!/usr/bin/env bash
# Build only the Linux arm64 model service. Inputs must already be staged
# locally. Keep all compilers and intermediate products in a new private path.
set -euo pipefail
umask 022
if [[ $# -lt 2 || $# -gt 3 || ${EUID} -eq 0 ]]; then
  echo 'Usage as a non-root user: bash cross-build.sh /path/to/cache /new/work/path [jobs]' >&2
  exit 2
fi
S=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd -P)
cache=$1
D=$2
jobs=${3:-4}
[[ $jobs =~ ^[1-9][0-9]?$ ]]
/usr/bin/python3 -E -s -S -B "$S/inputs.py" stage --cache "$cache" --work "$D"
T="$D/tool"
B=build
export HOME="$D" TMPDIR="$D" XDG_CACHE_HOME="$D"
export PATH="$T/usr/bin:/usr/bin:/bin" LD_LIBRARY_PATH="$T/usr/lib/x86_64-linux-gnu"
export LC_ALL=C.UTF-8 SOURCE_DATE_EPOCH=1798437963 TZ=UTC
unset HF_WEBUI_VERSION HF_UI_VERSION CFLAGS CXXFLAGS CMAKE_TOOLCHAIN_FILE LDFLAGS
cd "$D"
flags="-march=armv8-a -mtune=cortex-a76 -ffile-prefix-map=$D=/usr/src/deskpet-model -ffunction-sections -fdata-sections"
linkflags="-Wl,-z,max-page-size=65536,-z,common-page-size=16384,-z,relro,-z,now,-z,noexecstack,--as-needed,--gc-sections -pie"
cmake -S src -B "$B" -G Ninja \
  -DCMAKE_SYSTEM_NAME=Linux -DCMAKE_SYSTEM_PROCESSOR=aarch64 \
  -DCMAKE_BUILD_TYPE=Release -DCMAKE_POSITION_INDEPENDENT_CODE=ON \
  -DCMAKE_SYSROOT="$T" -DCMAKE_SKIP_RPATH=ON -DCMAKE_EXPORT_COMPILE_COMMANDS=ON \
  -DCMAKE_C_COMPILER="$T/usr/bin/aarch64-linux-gnu-gcc-13" \
  -DCMAKE_CXX_COMPILER="$T/usr/bin/aarch64-linux-gnu-g++-13" \
  -DCMAKE_AR="$T/usr/bin/aarch64-linux-gnu-ar" \
  -DCMAKE_RANLIB="$T/usr/bin/aarch64-linux-gnu-ranlib" \
  -DCMAKE_C_FLAGS="$flags" -DCMAKE_CXX_FLAGS="$flags" \
  -DCMAKE_EXE_LINKER_FLAGS="$linkflags" \
  -DCMAKE_C_FLAGS_RELEASE="-O3 -DNDEBUG" -DCMAKE_CXX_FLAGS_RELEASE="-O3 -DNDEBUG" \
  -DCMAKE_FIND_ROOT_PATH_MODE_PROGRAM=NEVER \
  -DCMAKE_FIND_ROOT_PATH_MODE_LIBRARY=ONLY \
  -DCMAKE_FIND_ROOT_PATH_MODE_INCLUDE=ONLY \
  -DCMAKE_FIND_ROOT_PATH_MODE_PACKAGE=ONLY \
  -DCMAKE_DISABLE_FIND_PACKAGE_Git=ON -DGIT_EXECUTABLE:FILEPATH=OFF -DGIT_EXE:FILEPATH=OFF \
  -DFETCHCONTENT_FULLY_DISCONNECTED=ON -DBUILD_SHARED_LIBS=OFF \
  -DLLAMA_BUILD_NUMBER=13743 -DLLAMA_BUILD_COMMIT=7635c1fd4 \
  -DLLAMA_BUILD_IS_DEV=OFF -DLLAMA_TOOLS_INSTALL=OFF -DLLAMA_BUILD_APP=OFF \
  -DLLAMA_BUILD_TESTS=OFF -DLLAMA_BUILD_EXAMPLES=OFF -DLLAMA_BUILD_TOOLS=ON \
  -DLLAMA_BUILD_COMMON=ON -DLLAMA_BUILD_SERVER=ON -DLLAMA_BUILD_UI=OFF \
  -DLLAMA_USE_PREBUILT_UI=OFF -DLLAMA_UI_HUGGING_FACE=OFF \
  -DLLAMA_CONNECT=OFF -DLLAMA_OPENSSL=OFF -DLLAMA_SUBPROCESS=OFF \
  -DLLAMA_LLGUIDANCE=OFF -DGGML_BACKEND_DL=OFF -DGGML_RPC=OFF \
  -DGGML_CCACHE=OFF -DGGML_NATIVE=OFF -DGGML_CPU=ON \
  -DGGML_CPU_ARM_ARCH=armv8.2-a+dotprod+fp16 -DGGML_CPU_KLEIDIAI=OFF \
  -DGGML_OPENMP=ON -DGGML_BLAS=OFF -DGGML_LLAMAFILE=OFF
grep -q -- '-DHF_ENABLED=OFF -DBUILD_UI=OFF' "$B/build.ninja"
test ! -e "$D/src/ui/apps/chat/dist"
nice -n 12 cmake --build "$B" --target llama-server --parallel "$jobs"
grep -Fq '/* #undef LLAMA_UI_HAS_ASSETS */' "$B/ui/apps/chat/ui.h"
grep -Fq 'std::array<llama_ui_asset, 0> g_assets' "$B/ui/apps/chat/ui.cpp"
grep -Fq 'int LLAMA_BUILD_NUMBER = 13743;' "$B/common/build-info.cpp"
grep -Fq 'char const * LLAMA_COMMIT = "7635c1fd4";' "$B/common/build-info.cpp"
aarch64-linux-gnu-strip --strip-unneeded -o "$D/llama-server" "$B/bin/llama-server"
aarch64-linux-gnu-readelf -lWdV "$D/llama-server" > "$D/readelf.txt"
/usr/bin/python3 -E -s -S -B "$S/inspect_elf.py" "$D/llama-server" > "$D/verified-elf.json"
sha256sum "$D/llama-server"
