use crate::parser::Parser;
use crate::term::Term;
use std::hint::black_box;
use std::time::Instant;
fn plain(size: usize) -> Vec<u8> {
    let mut v = Vec::with_capacity(size + 128);
    let mut n = 0u64;
    while v.len() < size {
        v.extend_from_slice(
            format!("line {n:08} of plain text with a few words to fill the screen up\r\n").as_bytes(),
        );
        n += 1;
    }
    v
}
fn colored(size: usize) -> Vec<u8> {
    let mut v = Vec::with_capacity(size + 256);
    let mut n = 0u32;
    while v.len() < size {
        for w in ["src", "target", "Cargo.toml", "README.md", "main.rs"] {
            let (r, g, b) = ((n * 7) % 256, (n * 13) % 256, (n * 29) % 256);
            v.extend_from_slice(format!("\x1b[38;2;{r};{g};{b}m{w}\x1b[0m  ").as_bytes());
            n += 1;
        }
        v.extend_from_slice(b"\r\n");
    }
    v
}
fn tui(size: usize) -> Vec<u8> {
    let mut v = Vec::with_capacity(size + 4096);
    let mut frame = 0u32;
    while v.len() < size {
        v.extend_from_slice(b"\x1b[H");
        for row in 1..=40 {
            v.extend_from_slice(
                format!(
                    "\x1b[{row};1H\x1b[K\x1b[7m {frame:05} \x1b[0m list item {row:02} \x1b[1;32mok\x1b[0m"
                )
                .as_bytes(),
            );
        }
        frame += 1;
    }
    v
}
fn unicode(size: usize) -> Vec<u8> {
    let line = "h\u{e9}llo w\u{f6}rld \u{2014} \u{65e5}\u{672c}\u{8a9e}\u{306e}\u{30c6}\u{30ad}\u{30b9}\u{30c8} \u{2713} \u{2605} \u{2502} \u{3bb} \u{2192} \u{221e} \u{2026} \u{f1}and\u{fa}\r\n";
    let mut v = Vec::with_capacity(size + line.len());
    while v.len() < size {
        v.extend_from_slice(line.as_bytes());
    }
    v
}
fn region(size: usize) -> Vec<u8> {
    let mut v = Vec::with_capacity(size + 128);
    v.extend_from_slice(b"\x1b[2J\x1b[3;38r");
    let mut n = 0u32;
    while v.len() < size {
        v.extend_from_slice(
            format!("\x1b[38;1H\n\x1b[1;32m{n:06}\x1b[0m status line in a scroll region").as_bytes(),
        );
        n += 1;
    }
    v
}
fn run(name: &str, data: &[u8]) {
    let mut best = f64::MAX;
    for _ in 0..3 {
        let mut term = Term::new(120, 40);
        let mut parser = Parser::new();
        let t0 = Instant::now();
        for chunk in data.chunks(65536) {
            parser.advance(&mut term, chunk);
            term.replies.clear();
        }
        black_box(&term);
        best = best.min(t0.elapsed().as_secs_f64());
    }
    println!("{name:<8} {:>8.1} MB/s  ({:.0} ms)", data.len() as f64 / 1e6 / best, best * 1000.0);
}
pub fn run_all() {
    let size = 64 << 20;
    let workloads = [
        ("plain", plain(size)),
        ("colored", colored(size)),
        ("unicode", unicode(size)),
        ("tui", tui(size)),
        ("region", region(size)),
    ];
    for (name, data) in workloads {
        run(name, &data);
    }
}
