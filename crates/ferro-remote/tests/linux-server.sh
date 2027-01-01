#!/bin/bash
# Lets the Windows tests in Wine use an OpenSSH server on Linux:
#
#   crates/ferro-remote/tests/linux-server.sh FOLDER \
#       cargo test -p ferro-remote --target x86_64-pc-windows-gnu
#
# A Windows program cannot start and stop programs of Linux. So the tests put scripts into the
# folder, and this script runs them. The runner of Cargo starts Wine.
#
# Wine shows links of Linux as normal folders, and deletes what they lead to. So the runner must
# write-protect everything except a folder around FOLDER, and no test makes links of Linux.
set -eu
mkdir -p "$1"
folder=$(mktemp -d -p "$(realpath "$1")")
shift
export FERRO_TEST_SHELL=$folder
[ "$(id -u)" != 0 ] || mkdir -p /run/sshd

serve() {
    shopt -s nullglob
    while true; do
        for script in "$folder"/job-*/script; do
            job=${script%/script}
            mv "$script" "$job/running"
            (
                code=0
                bash "$job/running" > "$job/output" 2>&1 < /dev/null || code=$?
                echo $code > "$job/code.new"
                mv "$job/code.new" "$job/code"
            ) &
        done
        sleep 0.01
    done
}
serve &
server=$!
trap 'kill $server; rm -rf --one-file-system "$folder"' EXIT
"$@"
