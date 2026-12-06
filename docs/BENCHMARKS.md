# Benchmarks

Aeternus has two benchmarks. One measures the terminal core alone, the other measures the
whole program against other terminals. Both are meant to be run again on your own machine:
numbers from one computer say little about another.

## Core: `aeternus --bench`

Feeds 64 MB of generated output straight into the parser and the screen model, with no
window, PTY or GPU involved, and prints the best of three runs:

```sh
cargo build --release
./target/release/aeternus --bench
```

| workload | what it exercises |
|---|---|
| `plain` | ASCII lines that scroll into the scrollback |
| `colored` | a truecolor SGR sequence around every word, like `ls --color` or `eza` |
| `unicode` | accented Latin, CJK and symbols, like localized logs or `tree` |
| `tui` | cursor moves, erase-line and reverse video on a fixed screen, like `htop` |
| `region` | output inside a scroll region with a fixed header, like a status bar or `less` |

This is the benchmark to use when changing `parser.rs`, `term.rs` or `grid.rs`. For a
profile, build with debug symbols using the `profiling` profile
(`cargo build --profile profiling`) and run the binary under `perf record` or
`valgrind --tool=callgrind`.

### Since 1.6.0

Measured in MB/s on the same machine (2-core Intel Xeon, Linux), best of three runs:

| workload | 1.6.0 | now | change |
|---|---:|---:|---:|
| plain | 281 | 296 | +5% |
| colored | 234 | 321 | +38% |
| unicode | 112 | 170 | +52% |
| tui | 207 | 277 | +34% |
| region | 45 | 453 | ×10 |

What changed:

- **Scroll regions** used to copy every cell of the region on each new line. The grid now
  keeps a row index and scrolls by rotating it, so a scroll costs one blank row no matter how
  tall the region is. Full-screen scrolling uses the same path.
- **CSI sequences** with only numbers and `;` (cursor moves, SGR colors, erase) are parsed in
  one pass over the buffer instead of a state change per byte. Anything unusual (`:`
  sub-parameters, intermediates, control characters, a split across reads) falls back to the
  full state machine.
- **UTF-8** characters that arrive whole are decoded inline instead of byte by byte.
- **Rendering** no longer allocates a vector for every glyph on every frame.

The fast paths are tested against the byte-by-byte parser on random input, so they must
produce exactly the same result.

## Startup: `AETERNUS_TRACE_STARTUP=1`

With this variable set, Aeternus prints the time since launch at each step until the first
frame is on screen, and when the full font set is ready:

```console
$ AETERNUS_TRACE_STARTUP=1 aeternus
aeternus: startup     2.3 ms  config loaded
aeternus: startup    28.2 ms  event loop
aeternus: startup    31.1 ms  window created
aeternus: startup    31.2 ms  gpu instance
aeternus: startup    32.6 ms  gpu adapter
aeternus: startup    45.8 ms  gpu device
aeternus: startup    54.4 ms  pipelines
aeternus: startup    54.5 ms  fonts ready
aeternus: startup    54.6 ms  cell metrics
aeternus: startup    54.7 ms  renderer ready
aeternus: startup    64.0 ms  shell started
aeternus: startup    88.1 ms  first frame presented
aeternus: startup    88.2 ms  fallback fonts ready
```

What happens in parallel:

- The Vulkan instance is created on its own thread while the window opens. OpenGL ES is
  tried only when no Vulkan adapter works (or when `WGPU_BACKEND` asks for it).
- Fonts load in two steps on another thread. First only the configured family, found with
  `fc-list`, which is enough to measure the cell and draw the first frame. Then the whole
  system font set, used for fallback (CJK, emoji, symbols), replaces it as soon as it is
  ready. Both steps prepare the regular, bold, italic and bold italic faces ahead of time, so
  the first bold or italic text does not stall a frame. If the family is not found, Aeternus
  waits for the full set, as before.
- On exit, the shells are reaped and the process ends without tearing down GPU objects one by
  one.

On the Xeon E3-1230 v2 with the RX 550 above, before these changes the first frame came
at 193 ms, with 77 ms spent matching the font against every installed face and 32 ms creating
the Vulkan instance, one after the other. With these changes the first frame comes at
101 ms; the full font set follows at 353 ms, in the background.

## Whole program: `bench/throughput.sh`

Launches each installed terminal running `cat` on a large file and times it from launch until
the window closes. Startup is measured separately (running `true`) and subtracted, so the
MB/s columns are steady-state throughput. Each cell is the median of several runs.

```sh
cargo build --release
AETERNUS=target/release/aeternus bench/throughput.sh
```

Settings come from the environment; see `bench/throughput.sh --help`. It knows Aeternus,
kitty, Alacritty, foot, WezTerm, Ghostty and xterm, and skips the ones that are not installed.
Every terminal runs with its default configuration.

For numbers worth comparing:

- run it in your normal graphical session, on AC power, with nothing else busy;
- give every terminal the same window size and font size (their defaults differ, and a bigger
  window means more to draw);
- keep in mind that throughput is only part of the story: input latency, which this script
  does not measure, matters more when typing. Typometer or a high-speed camera are the usual
  tools for that.

### Real hardware

Intel Xeon E3-1230 v2, AMD Radeon RX 550 (RADV), Zorin OS 18.1 on Wayland, 64 MB per
workload, five runs. Every terminal ran with its default configuration and window size, and
the other terminals are the versions in the Zorin 18.1 repositories:

| terminal | startup (ms) | plain (MB/s) | colored (MB/s) | unicode (MB/s) | scroll-region (MB/s) |
|---|---:|---:|---:|---:|---:|
| Aeternus (unreleased) | 316 | 78.4 | 87.4 | 55.2 | 67.4 |
| foot | 75 | 72.0 | 88.1 | 39.9 | 63.2 |
| Alacritty | 232 | 33.6 | 43.8 | 37.4 | 38.3 |
| kitty | 944 | 17.6 | 25.4 | 19.1 | 18.1 |

kitty limits how often it redraws by default (`repaint_delay`, `input_delay`,
`sync_to_monitor`), which costs it a lot in a test like this one; its numbers reflect those
defaults, not how fast it can go when tuned.

### Example run

From a headless container with **software rendering** (llvmpipe under Xvfb, 2 CPU cores,
32 MB per workload, five runs, default window sizes). Without a GPU, drawing costs far more
than it normally would, and each terminal suffers from that differently, so read this as a
demonstration of the script, not as a ranking:

| terminal | startup (ms) | plain (MB/s) | colored (MB/s) | unicode (MB/s) | scroll-region (MB/s) |
|---|---:|---:|---:|---:|---:|
| Aeternus (unreleased) | 142 | 115.6 | 130.5 | 77.7 | 120.7 |
| kitty 0.32.2 | 222 | 37.7 | 44.9 | 42.3 | 42.5 |
| Alacritty 0.13.2 | 102 | 50.4 | 61.9 | 47.9 | 57.2 |
| xterm 390 | 29 | 44.1 | 43.4 | 34.7 | 45.9 |

In the same setup, Aeternus 1.6.0 measured 113.8 / 104.1 / 55.4 / 66.0 MB/s, so the core
changes above show up end to end too.

Results from real hardware are welcome in a pull request that adds a table here with the
CPU, GPU, driver, compositor, window size and the versions tested.
