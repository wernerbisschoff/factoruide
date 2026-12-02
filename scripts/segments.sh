#!/bin/sh
# Sample guides for review: one per level window, plus the whole run as one guide.
#
#   scripts/segments.sh [--window N] [--to-level L] [--effort E]
#
# FG_EDITION (forever), FG_RACE and FG_CLASS pick the character, FG_OUT the directory
# (default .scratch/segments), FG_FROM the level the windows start at (default 1). Each window is
# planned from a fresh character of that level, so a window shows what the planner does when it
# starts there, not a slice of the long guide: read them for local quality and the long one for
# how the zones fit together.
#
# Every window writes two files: <name>.log (the planner's numbers, notes and guide checks) and
# <name>.txt (its steps, `fg show --full`). A reviewer reads the .txt, quotes step numbers.
set -eu
cd "$(dirname "$0")/.."

edition=${FG_EDITION:-forever}
race=${FG_RACE:-skyborne_horde}
class=${FG_CLASS:-hunter}
out=${FG_OUT:-.scratch/segments}
from=${FG_FROM:-1}
window=5
to=${FG_TO_LEVEL:-25}
effort=${FG_EFFORT:-1}

while [ $# -gt 0 ]; do
    case $1 in
    --window) window=$2 ;;
    --to-level) to=$2 ;;
    --effort) effort=$2 ;;
    *)
        sed -n '3,5p' "$0" | cut -c3- >&2
        exit 2
        ;;
    esac
    shift 2
done

cargo build --release --quiet -p fg
fg=target/release/fg

plan() { # FROM TO
    name=$race-$class-$1-$2
    "$fg" --edition "$edition" --routes "$out/routes" --addon-dir "$out/addon" \
        route --race "$race" --class "$class" --from-level "$1" --to-level "$2" --effort "$effort" \
        --name "$race-$class-$1-$2" >"$out/$name.log" 2>&1
    "$fg" --edition "$edition" --routes "$out/routes" show --full "$race-$class-$1-$2" \
        >"$out/$name.txt" 2>&1
    printf '%-28s %s\n' "$1-$2" "$(grep -m1 -E ' level [0-9]+ -> ' "$out/$name.log" | sed 's/^ *//')"
}

mkdir -p "$out/routes" "$out/addon"
plan "$from" "$to"

level=$from
while [ $((level + window)) -le "$to" ]; do
    plan "$level" $((level + window))
    level=$((level + window))
done
# A remainder shorter than a window still deserves its own sample.
if [ "$level" -lt "$to" ]; then
    plan "$level" "$to"
fi
