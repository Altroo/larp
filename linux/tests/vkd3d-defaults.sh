#!/usr/bin/env bash
# Tests the vkd3d-proton defaults linux/run.sh picks (docs/linux.md, "Pipelines
# kept between launches") on fake Proton trees: no Steam, Wine or GPU needed.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd -P)"
# shellcheck source=/dev/null
source "$REPO_ROOT/linux/common.sh"

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
FAILS=0

check() {  # check <name> <expected> <actual>
  if [[ "$2" == "$3" ]]; then
    printf 'ok   %s\n' "$1"
  else
    printf 'FAIL %s: expected "%s", got "%s"\n' "$1" "$2" "$3"
    FAILS=$((FAILS + 1))
  fi
}

# A fake Proton whose d3d12core.dll carries vkd3d-proton's engine version as the
# real one does: the string "vkd3d", NUL, the version, NUL.
fake_proton() {  # fake_proton <name> <version or empty>
  local dir="$WORK/$1" dlls="$WORK/$1/files/lib/wine/vkd3d-proton/x86_64-windows"
  mkdir -p "$dlls"
  : > "$dir/proton"
  printf 'MZ\0padding\0Vulkan %%u.%%u not supported\0vkd3d\0%s\0vkd3d-proton - build\0' "$2" > "$dlls/d3d12core.dll"
  printf '%s\n' "$dir"
}

check 'version 3.2.0' 3.2.0 "$(larp_vkd3d_proton_version "$(fake_proton p32 3.2.0)")"
check 'version 3.0' 3.0 "$(larp_vkd3d_proton_version "$(fake_proton p30 3.0)")"
check 'no version' '' "$(larp_vkd3d_proton_version "$(fake_proton pnone '')")"
check 'no dll' '' "$(larp_vkd3d_proton_version "$WORK/missing")"
for v in 3.2 3.2.0 3.10.1 4.0; do
  check "$v >= 3.2" yes "$(larp_version_at_least "$v" 3.2 && echo yes || echo no)"
done
for v in 3.1.0 3.0 2.14 ''; do
  check "'$v' < 3.2" no "$(larp_version_at_least "$v" 3.2 && echo yes || echo no)"
done

# run.sh --print-env on a fake game, larp.exe and Proton.
mkdir -p "$WORK/game" "$WORK/repo/linux" "$WORK/repo/target/x86_64-pc-windows-msvc/release"
: > "$WORK/game/game_scarlett_master.exe"
: > "$WORK/repo/target/x86_64-pc-windows-msvc/release/larp.exe"
cp "$REPO_ROOT"/linux/*.sh "$WORK/repo/linux/"

print_env() {  # print_env <proton> <gpu> [NAME=value...]: the --print-env lines
  local proton="$1" gpu="$2"
  shift 2
  env -u VKD3D_CONFIG -u VKD3D_SHADER_CACHE_PATH -u VKD3D_DISABLE_EXTENSIONS -u VKD3D_DEBUG -u LARP_DIAG \
    -u LARP_PIPELINE_BLOBS -u __GL_SHADER_DISK_CACHE_SIZE -u __GL_SHADER_DISK_CACHE_SKIP_CLEANUP \
    LARP_LINUX_CONFIG=/dev/null LARP_HOME="$WORK/home" LARP_PRELOAD_THREADS=8 \
    LARP_NO_NIX_AUTO=1 PROTONPATH="$proton" "$@" \
    "$WORK/repo/linux/run.sh" --print-env --gpu "$gpu" "$WORK/game" 2>/dev/null
}
field() {  # field <name>: its value in print_env's output on stdin
  sed -n "s/^$1:[[:space:]]*//p"
}

out="$(print_env "$WORK/p32" nvidia)"
check 'nvidia, 3.2: VKD3D_CONFIG' pipeline_library_app_cache,no_descriptor_heap "$(field VKD3D_CONFIG <<< "$out")"
check 'nvidia, 3.2: cache path' 0 "$(field VKD3D_SHADER_CACHE_PATH <<< "$out")"
check 'nvidia, 3.2: extensions' VK_NV_raw_access_chains "$(field VKD3D_DISABLE_EXTENSIONS <<< "$out")"

# NVIDIA's GL/Vulkan shader cache: under 4 GiB (its .toc's 32-bit offsets), its cleanup left on (#1841).
check 'nvidia: shader cache under 4 GiB' 4026531840 "$(field __GL_SHADER_DISK_CACHE_SIZE <<< "$out")"
check 'nvidia: shader cache cleanup left on' '' "$(field __GL_SHADER_DISK_CACHE_SKIP_CLEANUP <<< "$out")"
out="$(print_env "$WORK/p32" nvidia __GL_SHADER_DISK_CACHE_SIZE=1000 __GL_SHADER_DISK_CACHE_SKIP_CLEANUP=1)"
check 'nvidia: shader cache size set wins' 1000 "$(field __GL_SHADER_DISK_CACHE_SIZE <<< "$out")"
check 'nvidia: SKIP_CLEANUP set wins' 1 "$(field __GL_SHADER_DISK_CACHE_SKIP_CLEANUP <<< "$out")"

out="$(print_env "$WORK/p30" nvidia)"
check 'nvidia, 3.0: cache path left' '' "$(field VKD3D_SHADER_CACHE_PATH <<< "$out")"

out="$(print_env "$WORK/p32" amd)"
check 'amd, 3.2: VKD3D_CONFIG' pipeline_library_app_cache "$(field VKD3D_CONFIG <<< "$out")"
check 'amd, 3.2: cache path' 0 "$(field VKD3D_SHADER_CACHE_PATH <<< "$out")"
check 'amd: extensions left' '' "$(field VKD3D_DISABLE_EXTENSIONS <<< "$out")"

out="$(print_env "$WORK/p32" amd LARP_PIPELINE_BLOBS=0)"
check 'blobs off: VKD3D_CONFIG' '' "$(field VKD3D_CONFIG <<< "$out")"
check 'blobs off: cache path' '' "$(field VKD3D_SHADER_CACHE_PATH <<< "$out")"

out="$(print_env "$WORK/p32" nvidia VKD3D_CONFIG=mine VKD3D_SHADER_CACHE_PATH=/x)"
check "user's VKD3D_CONFIG kept" mine "$(field VKD3D_CONFIG <<< "$out")"
check "user's cache path kept" /x "$(field VKD3D_SHADER_CACHE_PATH <<< "$out")"

out="$(print_env "$WORK/p32" nvidia LARP_DIAG=fault)"
check 'LARP_DIAG=fault' pipeline_library_app_cache,no_descriptor_heap,breadcrumbs_sync,fault \
  "$(field VKD3D_CONFIG <<< "$out")"

if [[ "$FAILS" -ne 0 ]]; then
  printf '%d failed\n' "$FAILS"
  exit 1
fi
printf 'all passed\n'
