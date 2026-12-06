#!/bin/sh
set -eu
export LC_ALL=C

RUNS=${RUNS:-5}
SIZE_MB=${SIZE_MB:-64}
TERMINALS=${TERMINALS:-"aeternus kitty alacritty foot wezterm ghostty xterm"}
WORKLOADS=${WORKLOADS:-"plain colored unicode scroll-region"}
AETERNUS=${AETERNUS:-aeternus}
WORK=${WORK:-"${TMPDIR:-/tmp}/aeternus-bench"}

usage() {
    cat <<USAGE
usage: bench/throughput.sh [-h]

Measures how long each installed terminal takes to display the same output, from
launch until the program inside exits. Startup time is measured separately (running
'true') and subtracted, so the MB/s column is the steady-state throughput.

Environment:
  RUNS=$RUNS              runs per terminal and workload (the median is reported)
  SIZE_MB=$SIZE_MB             size of each workload
  TERMINALS="$TERMINALS"
  WORKLOADS="$WORKLOADS"
  AETERNUS=$AETERNUS      aeternus binary to test (e.g. target/release/aeternus)
  WORK=$WORK

Run it from a graphical session with nothing else busy, with every window at the same
size (the defaults of each terminal differ; the table reports what was used). Results
are printed as a Markdown table.
USAGE
}

[ "${1:-}" = -h ] || [ "${1:-}" = --help ] && { usage; exit 0; }

mkdir -p "$WORK"
BYTES=$((SIZE_MB * 1024 * 1024))

gen() {
    out="$WORK/$1.txt"
    [ -s "$out" ] && return 0
    case $1 in
        plain)
            awk -v n="$BYTES" 'BEGIN { s = 0; i = 0; while (s < n) { l = sprintf("line %08d of plain text with a few words to fill the screen up", i++); print l; s += length(l) + 1 } }' > "$out" ;;
        colored)
            awk -v n="$BYTES" 'BEGIN { s = 0; i = 0; split("src target Cargo.toml README.md main.rs", w, " "); while (s < n) { l = ""; for (k = 1; k <= 5; k++) { i++; l = l sprintf("\033[38;2;%d;%d;%dm%s\033[0m  ", (i*7)%256, (i*13)%256, (i*29)%256, w[k]) } print l; s += length(l) + 1 } }' > "$out" ;;
        unicode)
            awk -v n="$BYTES" 'BEGIN { s = 0; while (s < n) { l = "héllo wörld — 日本語のテキスト ✓ ★ │ λ → ∞ … ñandú çà"; print l; s += length(l) * 2 + 1 } }' > "$out" ;;
        scroll-region)
            awk -v n="$BYTES" 'BEGIN { s = 0; i = 0; printf "\033[2J\033[3;20r"; while (s < n) { l = sprintf("\033[20;1H\n\033[1;32m%06d\033[0m status line in a scroll region", i++); printf "%s", l; s += length(l) } printf "\033[r" }' > "$out" ;;
        *) echo "unknown workload: $1" >&2; exit 2 ;;
    esac
}

now() {
    date +%s.%N
}

run_in() {
    term=$1
    cmd=$2
    case $term in
        aeternus)
            cfg="$WORK/aeternus.toml"
            printf '[terminal]\nshell = "sh -c \\"%s\\""\n' "$cmd" > "$cfg"
            "$AETERNUS" --config "$cfg" ;;
        kitty) kitty --config NONE -o confirm_os_window_close=0 sh -c "$cmd" ;;
        alacritty) alacritty --config-file /dev/null -e sh -c "$cmd" ;;
        foot) foot --config /dev/null sh -c "$cmd" ;;
        wezterm) wezterm --config-file /dev/null start --always-new-process -- sh -c "$cmd" ;;
        ghostty) ghostty --config-default-files=false -e sh -c "$cmd" ;;
        xterm) xterm -e sh -c "$cmd" ;;
    esac
}

has() {
    case $1 in
        aeternus) command -v "$AETERNUS" >/dev/null 2>&1 ;;
        *) command -v "$1" >/dev/null 2>&1 ;;
    esac
}

median() {
    sort -n | awk '{ a[NR] = $1 } END { if (NR % 2) print a[(NR + 1) / 2]; else print (a[NR / 2] + a[NR / 2 + 1]) / 2 }'
}

timed() {
    i=0
    while [ "$i" -lt "$RUNS" ]; do
        s=$(now)
        run_in "$1" "$2" >/dev/null 2>&1 || :
        e=$(now)
        echo "$e $s" | awk '{ printf "%.4f\n", $1 - $2 }'
        i=$((i + 1))
    done | median
}

for w in $WORKLOADS; do
    gen "$w"
done

printf '| terminal | startup (ms) |'
for w in $WORKLOADS; do printf ' %s (MB/s) |' "$w"; done
printf '\n|---|---:|'
for w in $WORKLOADS; do printf -- '---:|'; done
printf '\n'

for t in $TERMINALS; do
    has "$t" || continue
    start=$(timed "$t" "true")
    printf '| %s | %.0f |' "$t" "$(echo "$start" | awk '{ print $1 * 1000 }')"
    for w in $WORKLOADS; do
        f="$WORK/$w.txt"
        size=$(wc -c < "$f")
        total=$(timed "$t" "cat $f")
        echo "$size $total $start" | awk '{ d = $2 - $3; if (d <= 0) printf " n/a |"; else printf " %.1f |", $1 / 1048576 / d }'
    done
    printf '\n'
done
