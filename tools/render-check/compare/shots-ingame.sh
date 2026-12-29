#!/bin/bash
# shots-ingame.sh OUT: the game's race picture (headless game, software adapter, 960x540), one run a drive (a drive
# starts only from the front end). Lines of $DRIVES: NAME COURSE CAR. env: GTL_GAME (the game binary), OVOL (the
# installs), GTL_TREE (the repository).
set -u
out=$1; mkdir -p "$out"
G=${GTL_GAME:-${CARGO_TARGET_DIR:-target}/release/game}
o=${OVOL:-$HOME/.cache/gt-legacy/ovol}; w=${GTL_TREE:-$(cd "$(dirname "$0")/../../.." && pwd)}; m=$HOME/.cache/gt-legacy/menu-test
DRIVES=${DRIVES:-"day-gt2laguna-gt2-a-a7r laguna gt2-a-a7r
day-gt2laguna-gt3-ho0068 laguna gt3-ho0068
day-gt2laguna-gt4-asl-0001 laguna gt4-asl-0001
day-gt2laguna-gt1-car-058 laguna gt1-car-058
night-gt2roma-gt2-a-a7r roma_night gt2-a-a7r
night-gt2roma-gt3-ho0068 roma_night gt3-ho0068
night-gt2roma-gt4-asl-0001 roma_night gt4-asl-0001
day-gt4laguna-gt4-asl-0001 gt4-laguna gt4-asl-0001
day-gt4laguna-gt3-ho0068 gt4-laguna gt3-ho0068
day-gt4laguna-gt2-a-a7r gt4-laguna gt2-a-a7r
night-gt4route5-gt4-asl-0001 gt4-route5 gt4-asl-0001
night-gt4route5-gt3-ho0068 gt4-route5 gt3-ho0068
night-gt3route5-gt3-ho0068 gt3-route5-dry gt3-ho0068
day-gt3laguna-gt3-ni0026 gt3-laguna gt3-ni0026
day-gt3laguna-gt4-niss0007 gt3-laguna gt4-niss0007
day-gt1mountain-gt1-car-176 gt1-mountain gt1-car-176
day-gt1mountain-gt4-mazd0028 gt1-mountain gt4-mazd0028"}
ulimit -v 9000000
echo "$DRIVES" | while read -r name course car; do
  [ -n "$name" ] || continue
  printf 'drive %s car %s\nwait 2\nshot %s\n' "$course" "$car" "$name" > "$out/$name.txt"
  GTL_RENDER_ADAPTER=${GTL_RENDER_ADAPTER:-software} MALLOC_ARENA_MAX=2 nice -n 19 "$G" --headless "$out/run-$name" --script "$out/$name.txt" \
    --display-hz 30 --size 960x540 --ovol-root "$o/gt2" --ovol-root "$o/gt1" --ovol-root "$o/gt3" --ovol-root "$o/gt4" \
    --bg "$w/assets/images/gt-menu-bg.png" --art "$w/assets/images" --layout "$w/assets/menu/gt-menu-v2.json" --ui2d-root "$m/ui2d" > "$out/$name.log" 2>&1
  mv -f "$out/run-$name/$name.png" "$out/$name.png" 2>/dev/null && echo "$name ok" || echo "$name FAILED (see $out/$name.log)"
done
