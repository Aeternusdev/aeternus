use winit::window::CursorIcon;

use super::{
    Notification, Term, Urgency, NOTIFY_BODY_MAX, NOTIFY_QUEUE_MAX, NOTIFY_TITLE_MAX, POINTER_STACK_MAX,
};

impl Term {
    fn push_notification(&mut self, mut n: Notification) {
        if n.title.trim().is_empty() {
            n.title = std::mem::take(&mut n.body);
        }
        if n.title.trim().is_empty() || self.notifications.len() >= NOTIFY_QUEUE_MAX {
            return;
        }
        truncate_chars(&mut n.title, NOTIFY_TITLE_MAX);
        truncate_chars(&mut n.body, NOTIFY_BODY_MAX);
        self.notifications.push(n);
    }
    pub(super) fn osc9(&mut self, rest: &[u8]) {
        let head = rest.split(|&b| b == b';').next().unwrap_or(&[]);
        if !head.is_empty() && head.iter().all(u8::is_ascii_digit) {
            return;
        }
        let mut n = Notification::new();
        n.title = String::from_utf8_lossy(rest).into_owned();
        self.push_notification(n);
    }
    pub(super) fn osc777(&mut self, rest: &[u8]) {
        let mut it = rest.splitn(3, |&b| b == b';');
        if it.next() != Some(b"notify") {
            return;
        }
        let mut n = Notification::new();
        n.title = String::from_utf8_lossy(it.next().unwrap_or(&[])).into_owned();
        n.body = String::from_utf8_lossy(it.next().unwrap_or(&[])).into_owned();
        self.push_notification(n);
    }
    pub(super) fn osc99(&mut self, rest: &[u8]) {
        let mut it = rest.splitn(2, |&b| b == b';');
        let meta = it.next().unwrap_or(&[]);
        let payload = it.next().unwrap_or(&[]);
        let (mut id, mut done, mut part, mut base64) = (String::new(), true, &b"title"[..], false);
        let (mut urgency, mut when) = (None, None);
        for kv in meta.split(|&b| b == b':') {
            let mut kv = kv.splitn(2, |&b| b == b'=');
            let key = kv.next().unwrap_or(&[]);
            let val = kv.next().unwrap_or(&[]);
            match key {
                b"i" => id = String::from_utf8_lossy(val).into_owned(),
                b"d" => done = val != b"0",
                b"p" => part = val,
                b"e" => base64 = val == b"1",
                b"u" => {
                    urgency = match val {
                        b"0" => Some(Urgency::Low),
                        b"2" => Some(Urgency::Critical),
                        _ => Some(Urgency::Normal),
                    }
                }
                b"o" => when = Some(val != b"always"),
                _ => {}
            }
        }
        let mut n = match self.notify_partial.take() {
            Some((pid, n)) if pid == id => n,
            _ => Notification::new(),
        };
        if let Some(u) = urgency {
            n.urgency = u;
        }
        if let Some(w) = when {
            n.only_unfocused = w;
        }
        let text = if base64 {
            base64_decode(payload).map(|b| String::from_utf8_lossy(&b).into_owned())
        } else {
            Some(String::from_utf8_lossy(payload).into_owned())
        };
        let target = match part {
            b"title" => Some(&mut n.title),
            b"body" => Some(&mut n.body),
            b"?" => return,
            _ => None,
        };
        if let (Some(target), Some(text)) = (target, text) {
            if target.len() + text.len() <= NOTIFY_BODY_MAX * 4 {
                target.push_str(&text);
            }
        }
        if done {
            self.push_notification(n);
        } else {
            self.notify_partial = Some((id, n));
        }
    }
    pub fn pointer_shape(&self) -> Option<CursorIcon> {
        self.pointer_stack.last().copied()
    }
    pub(super) fn osc22(&mut self, rest: &[u8]) {
        let text = String::from_utf8_lossy(rest);
        let (op, names) = match text.chars().next() {
            Some(c @ ('=' | '>' | '<' | '?')) => (c, &text[1..]),
            _ => ('=', &text[..]),
        };
        match op {
            '?' => {
                let answers: Vec<&str> = names
                    .split(',')
                    .map(|n| match n {
                        "__current__" => self.pointer_shape().map_or("0", |i| i.name()),
                        "__default__" => CursorIcon::Text.name(),
                        "__grabbed__" => CursorIcon::Default.name(),
                        n if pointer_icon(n).is_some() => "1",
                        _ => "0",
                    })
                    .collect();
                let s = format!("\x1b]22;{}\x1b\\", answers.join(","));
                self.reply(&s);
            }
            '<' => {
                self.pointer_stack.pop();
            }
            '=' if names.is_empty() => self.pointer_stack.clear(),
            _ => {
                let Some(icon) = names.split(',').find_map(pointer_icon) else { return };
                if op == '=' && !self.pointer_stack.is_empty() {
                    self.pointer_stack.pop();
                } else if self.pointer_stack.len() >= POINTER_STACK_MAX {
                    self.pointer_stack.remove(0);
                }
                self.pointer_stack.push(icon);
            }
        }
    }
}
fn truncate_chars(s: &mut String, max: usize) {
    if let Some((i, _)) = s.char_indices().nth(max) {
        s.truncate(i);
    }
}
fn pointer_icon(name: &str) -> Option<CursorIcon> {
    let name = name.trim();
    let css = match name {
        "left_ptr" | "arrow" | "top_left_arrow" => "default",
        "xterm" | "ibeam" => "text",
        "hand" | "hand1" | "hand2" | "pointing_hand" => "pointer",
        "watch" => "wait",
        "left_ptr_watch" => "progress",
        "question_arrow" | "whats_this" => "help",
        "cross" | "tcross" => "crosshair",
        "fleur" | "size_all" => "move",
        "sb_h_double_arrow" | "h_double_arrow" => "ew-resize",
        "sb_v_double_arrow" | "v_double_arrow" => "ns-resize",
        "top_side" => "n-resize",
        "bottom_side" => "s-resize",
        "left_side" => "w-resize",
        "right_side" => "e-resize",
        "top_left_corner" => "nw-resize",
        "top_right_corner" => "ne-resize",
        "bottom_left_corner" => "sw-resize",
        "bottom_right_corner" => "se-resize",
        "crossed_circle" | "forbidden" => "not-allowed",
        n => n,
    };
    css.parse().ok()
}
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
pub(super) fn parse_osc7(rest: &[u8]) -> Option<String> {
    let s = std::str::from_utf8(rest).ok()?;
    let after = s.strip_prefix("file://")?;
    let slash = after.find('/')?;
    let path = percent_decode(&after[slash..]);
    if path.is_empty() {
        None
    } else {
        Some(path)
    }
}
pub(super) fn parse_color_spec(s: &[u8]) -> Option<[u8; 3]> {
    let s = std::str::from_utf8(s).ok()?.trim();
    if let Some(hex) = s.strip_prefix('#') {
        return crate::colors::parse_hex(hex);
    }
    let rest = s.strip_prefix("rgb:")?;
    let mut it = rest.split('/');
    let comp = |s: &str| -> Option<u8> {
        if s.is_empty() || s.len() > 4 {
            return None;
        }
        let v = u32::from_str_radix(s, 16).ok()?;
        let max = (1u32 << (4 * s.len())) - 1;
        Some(((v * 255) / max.max(1)) as u8)
    };
    let r = comp(it.next()?)?;
    let g = comp(it.next()?)?;
    let b = comp(it.next()?)?;
    if it.next().is_some() {
        return None;
    }
    Some([r, g, b])
}
pub(super) fn base64_decode(data: &[u8]) -> Option<Vec<u8>> {
    fn val(b: u8) -> Option<u32> {
        match b {
            b'A'..=b'Z' => Some((b - b'A') as u32),
            b'a'..=b'z' => Some((b - b'a') as u32 + 26),
            b'0'..=b'9' => Some((b - b'0') as u32 + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let mut out = Vec::with_capacity(data.len() / 4 * 3);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for &b in data {
        if b == b'=' {
            break;
        }
        let v = val(b)?;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    Some(out)
}
