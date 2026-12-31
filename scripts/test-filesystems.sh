#!/usr/bin/env bash
# Runs the ferro-core tests on real file systems inside disk images.
#
#   scripts/test-filesystems.sh ext4 btrfs xfs exfat
#
# Needs root rights for mounting (sudo is used if you are not root). The tests themselves run as
# the user who starts the script. The images are private temporary files and are removed again.
set -euo pipefail
cd "$(dirname "$0")/.."

sudo=; [ "$(id -u)" = 0 ] || sudo=sudo
# Images in memory make flushing quick. The file system code that is tested stays the same.
if [ -w /dev/shm ]; then work=$(mktemp -d -p /dev/shm); else work=$(mktemp -d); fi
mounts=()
cleanup() {
    for m in "${mounts[@]}"; do $sudo umount "$m" || true; done
    rm -rf --one-file-system "$work"
}
trap cleanup EXIT

mapfile -t tests < <(cargo test -p ferro-core --tests --no-run --message-format=json 2>/dev/null |
    sed -n 's/.*"executable":"\([^"]*\)".*/\1/p')
[ "${#tests[@]}" -gt 0 ] || { echo "the tests do not build" >&2; exit 1; }

mount_image() { # type folder options
    truncate -s 600M "$work/$1.img"
    "mkfs.$1" "$work/$1.img" >/dev/null 2>&1
    mkdir "$2"
    $sudo mount -o "$3" "$work/$1.img" "$2"
    mounts+=("$2")
}

small="$work/small"
mkdir "$small"
$sudo mount -t tmpfs -o "size=4m,mode=0777" tmpfs "$small"
mounts+=("$small")

run() { # name, then environment
    local name=$1 log="$work/$1.log"; shift
    for test in "${tests[@]}"; do
        env "$@" "$test" ${FILTER:-} >>"$log" 2>&1 || { echo "FAILED on $name"; cat "$log"; return 1; }
    done
    echo "$name: $(grep -c '\.\.\. ok$' "$log") tests passed"
}

jobs=()
for type in "$@"; do
    case $type in
        exfat|vfat)
            # These cannot hold a home folder, so only the target is there.
            mount_image "$type" "$work/$type" "loop,uid=$(id -u),gid=$(id -g)"
            FILTER="fat_target" run "$type" FERRO_TEST_FAT="$work/$type" & jobs+=($!) ;;
        *)
            mount_image "$type" "$work/$type" loop
            $sudo chmod 0777 "$work/$type"
            run "$type" TMPDIR="$work/$type" FERRO_TEST_DIR="$work/$type" \
                FERRO_TEST_MOUNT="$work/$type" & jobs+=($!) ;;
    esac
done
FILTER=space_is_freed_on_a_real_disk run "full disk" FERRO_TEST_SMALL_DISK="$small" & jobs+=($!)
failed=0
for job in "${jobs[@]}"; do wait "$job" || failed=1; done
exit "$failed"
