#!/bin/sh
# Optional privileged fixture setup. Only synthetic paths inside a new
# namespace are populated. The worker always runs as the test user's UID.
set -eu
export PATH=/usr/bin:/bin
test "$(id -u)" = 0
test "$#" = 4
here=$(dirname "$(realpath "$0")")
for kind in accepted write others hardlink symlink directory unreadable group; do
    /usr/bin/unshare --mount --net --fork --propagation private \
        /usr/bin/python3 -IBS - "$1" "$2" "$kind" "$3" "$4" <"$here/credential-acl.py"
done
