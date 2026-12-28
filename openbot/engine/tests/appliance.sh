#!/bin/sh
# No host service or host network changes. The empty /run and both sockets
# exist only in an unprivileged test namespace, for the life of this process.
set -eu
test "$(id -u)" != 0
test "$#" -ge 2
node=$(realpath "$1")
engine=$(realpath "$2")
here=$(dirname "$(realpath "$0")")
shift 2
export OUTER_NS_NET="$(readlink /proc/self/ns/net)"
export OUTER_NS_MNT="$(readlink /proc/self/ns/mnt)"
export OUTER_NS_USER="$(readlink /proc/self/ns/user)"
exec unshare --user --map-current-user --keep-caps --mount --net --fork --propagation private \
  sh -ec '
    test "$(readlink /proc/self/ns/net)" != "$OUTER_NS_NET"
    test "$(readlink /proc/self/ns/mnt)" != "$OUTER_NS_MNT"
    mount -t tmpfs -o size=32m,nosuid,nodev,noexec,mode=0700 tmpfs /run
    test -z "$(ls -A /run)"
    exec setpriv --no-new-privs --inh-caps=-all --ambient-caps=-all python3 -IBu "$@"
  ' deskpet-test "$here/appliance.py" "$node" "$engine" "$@"
