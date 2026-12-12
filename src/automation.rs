//! Debug-build only: drive the UI from a command file for headless testing.
//! Set `WAYTYPE_AUTOMATION=/path/to/file`; append lines such as
//! `click 100 200`, `rclick x y`, `dclick x y`, `move x y`, `drag x0 y0 x1 y1`, `scroll dy`, `type text`.
//! Each command is consumed once (the file is read from the last offset).

use egui::{pos2, Event, PointerButton, Pos2, RawInput};
use std::collections::VecDeque;
use std::io::{Read, Seek, SeekFrom};

#[derive(Default)]
pub struct Automation {
    path: Option<String>,
    offset: u64,
    queue: VecDeque<Vec<Event>>,
}

impl Automation {
    pub fn from_env() -> Self {
        Automation { path: std::env::var("WAYTYPE_AUTOMATION").ok(), ..Default::default() }
    }

    fn poll(&mut self) {
        let Some(p) = &self.path else { return };
        let Ok(mut f) = std::fs::File::open(p) else { return };
        if f.seek(SeekFrom::Start(self.offset)).is_err() {
            return;
        }
        let mut s = String::new();
        let _ = f.read_to_string(&mut s);
        let Some(end) = s.rfind('\n') else { return };
        self.offset += end as u64 + 1;
        for line in s[..end].lines() {
            let w: Vec<&str> = line.split_whitespace().collect();
            let n = |i: usize| w.get(i).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
            let press = |p: Pos2, b: PointerButton, down: bool| Event::PointerButton { pos: p, button: b, pressed: down, modifiers: Default::default() };
            match w.first().copied() {
                Some("move") => self.queue.push_back(vec![Event::PointerMoved(pos2(n(1), n(2)))]),
                Some(c @ ("click" | "rclick" | "dclick")) => {
                    let p = pos2(n(1), n(2));
                    let b = if c == "rclick" { PointerButton::Secondary } else { PointerButton::Primary };
                    self.queue.push_back(vec![Event::PointerMoved(p)]);
                    for _ in 0..if c == "dclick" { 2 } else { 1 } {
                        self.queue.push_back(vec![press(p, b, true)]);
                        self.queue.push_back(vec![press(p, b, false)]);
                    }
                }
                Some("drag") => {
                    let (a, b) = (pos2(n(1), n(2)), pos2(n(3), n(4)));
                    self.queue.push_back(vec![Event::PointerMoved(a)]);
                    self.queue.push_back(vec![press(a, PointerButton::Primary, true)]);
                    for k in 1..=8 {
                        self.queue.push_back(vec![Event::PointerMoved(a + (b - a) * (k as f32 / 8.0))]);
                    }
                    self.queue.push_back(vec![press(b, PointerButton::Primary, false)]);
                }
                // `type some words`: the rest of the line as typed text (`\s` for a space)
                Some("type") => {
                    let t = line.trim_start().strip_prefix("type").unwrap_or("").trim_start().replace("\\s", " ");
                    for ch in t.chars() {
                        self.queue.push_back(vec![Event::Text(ch.to_string())]);
                    }
                }
                // `key Tab`, `key Escape`, `key ctrl+Z`: one key press
                Some("key") => {
                    let spec = w.get(1).copied().unwrap_or("");
                    let mut modifiers = egui::Modifiers::default();
                    let mut name = spec;
                    for part in spec.split('+') {
                        match part {
                            "ctrl" => modifiers.ctrl = true,
                            "shift" => modifiers.shift = true,
                            "alt" => modifiers.alt = true,
                            p => name = p,
                        }
                    }
                    modifiers.command = modifiers.ctrl;
                    if let Some(key) = egui::Key::from_name(name) {
                        self.queue.push_back(vec![Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers }]);
                        self.queue.push_back(vec![Event::Key { key, physical_key: Some(key), pressed: false, repeat: false, modifiers }]);
                    }
                }
                Some("scroll") => self.queue.push_back(vec![Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -n(1)), modifiers: Default::default(), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel }]),
                _ => {}
            }
        }
    }

    pub fn hook(&mut self, ctx: &egui::Context, raw: &mut RawInput) {
        if self.path.is_none() {
            return;
        }
        self.poll();
        if let Some(evs) = self.queue.pop_front() {
            raw.events.extend(evs);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
}
