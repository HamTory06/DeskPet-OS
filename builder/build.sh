#!/bin/bash
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd -P)"
exec python3 -B -u "$root/builder/noble.py" "$@"
