#!/usr/bin/env bash
# Exercise the package entry point with a stand-in for umu-run.
set -euo pipefail

linux_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
package="$work/test package"
mkdir -p "$package/linux" "$package/bin" "$work/proton" "$work/helpers" "$work/session logs"
cp "$linux_dir/"{common,run}.sh "$package/linux/"
touch "$package/bin/larp.exe" "$work/proton/proton"
cat > "$work/helpers/umu-run" <<'STUB'
#!/usr/bin/env bash
printf '%s\n' "$@" "$LARP_DATA_DIR" "$PROTONPATH" > "$TRACE"
printf '%s\n' "${PRESSURE_VESSEL_FILESYSTEMS_RW:-}" > "$TRACE.mounts"
STUB
chmod +x "$work/helpers/umu-run"

export TRACE="$work/invocation"
export PATH="$work/helpers:$PATH" PROTONPATH="$work/proton"
export LARP_LINUX_DATA="$work/run data" LARP_LINUX_CACHE="$work/cache"
export LARP_LINUX_LOG="$work/session logs/custom.txt" LARP_LINUX_CONFIG=/dev/null
export WINEPREFIX="/mnt/larp-zip-test-prefix-$$" PRESSURE_VESSEL_FILESYSTEMS_RW="/media/larp-zip-test-$$"
unset LARP_GAME_EXE LARP_DATA_DIR
printf 'original playback log\n' > "$LARP_LINUX_LOG"
# Use the same conversion as the actual launch and check argument boundaries.
source "$linux_dir/common.sh"
bash "$package/linux/run.sh" --zip-logs
diff -u <(printf '%s\n' "$package/bin/larp.exe" zip-logs --play-log \
    "$(larp_to_wine_path "$LARP_LINUX_LOG")" "$(larp_to_wine_path "$LARP_LINUX_DATA/data")" "$PROTONPATH") "$TRACE"
test "$(cat "$LARP_LINUX_LOG")" = 'original playback log'
mounts=":$(cat "$TRACE.mounts"):"
[[ "$mounts" == *":$WINEPREFIX:"* && "$mounts" == *":$PRESSURE_VESSEL_FILESYSTEMS_RW:"* ]]
if [[ "$work" == /mnt/* ]]; then
  for path in "$package" "$LARP_LINUX_DATA" "$(dirname "$LARP_LINUX_LOG")"; do
    [[ "$mounts" == *":$path:"* ]]
  done
fi

# Even without a play log the configured title directory can contain crashes.
export LARP_LINUX_LOG="$work/no-play.log" LARP_DATA_DIR='D:\existing title data'
bash "$package/linux/run.sh" --zip-logs
diff -u <(printf '%s\n' "$package/bin/larp.exe" zip-logs "$LARP_DATA_DIR" "$PROTONPATH") "$TRACE"
test ! -e "$LARP_LINUX_LOG"
