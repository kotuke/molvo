use super::{Page, State};
// Совместимость сохранённых координат: anchor хранит центр прежней полосы
// управления, а текст разворачивается вверх или вниз относительно её края.
const BASE: (f32, f32) = (232., 46.);
use rune::{Drag, Phase, Tx, WindowPlacement};
use serde::{Deserialize, Serialize};

const INSET: f32 = 12.;
const GRAB: f32 = 10.;
const RELEASE: f32 = 18.;
pub(super) const PADDING: f32 = 19.;
pub(super) const CONTROLS: f32 = 42.;
pub(super) const GAP: f32 = 10.;
pub(super) const LINE: f32 = 26.;
pub const MIN_HEIGHT: f32 = PADDING * 2. + CONTROLS + GAP + LINE;
pub const MAX_HEIGHT: f32 = MIN_HEIGHT + LINE * 9.;

unsafe extern "C" {
    fn molvi_pointer(out: *mut f64);
}
fn pointer() -> [f32; 8] {
    let mut out = [0.; 8];
    // Обработчик drag всегда выполняется в главном потоке AppKit.
    unsafe {
        molvi_pointer(out.as_mut_ptr());
    }
    out.map(|v| v as f32)
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Anchor {
    center: [f32; 2],
    centered: bool,
    dock: i8,
}
impl Anchor {
    fn resolve(self, [left, top, w, h]: [f32; 4]) -> [f32; 2] {
        let [mut x, mut y] = self.center;
        if self.centered {
            x = left + w / 2.;
        }
        match self.dock {
            1 => y = top + h - INSET - BASE.1 / 2.,
            2 => x = left + INSET + BASE.0 / 2.,
            3 => x = left + w - INSET - BASE.0 / 2.,
            _ => {}
        }
        [x, y]
    }
}
#[derive(Default, Clone, Copy)]
pub struct Gesture {
    offset: [f32; 2],
    locked: [bool; 2],
    old: Option<Anchor>,
    old_work: [f32; 4],
    moved: bool,
}
fn snap(value: f32, target: f32, locked: &mut bool) -> f32 {
    *locked = (value - target).abs() <= if *locked { RELEASE } else { GRAB };
    if *locked { target } else { value }
}
impl Gesture {
    fn place(
        &mut self,
        [mx, my, left, top, w, h, center, side]: [f32; 8],
        (width, height): (f32, f32),
        above: bool,
    ) -> Anchor {
        let raw_x = mx - self.offset[0];
        let raw_y = my - self.offset[1];
        let mut x = snap(raw_x, center, &mut self.locked[0]);
        let mut y = raw_y;
        let dock = if side == 0. {
            y = snap(raw_y, top + h - height / 2. - INSET, &mut self.locked[1]);
            1
        } else if side < 0. {
            x = snap(x, left + width / 2. + INSET, &mut self.locked[1]);
            2
        } else {
            x = snap(x, left + w - width / 2. - INSET, &mut self.locked[1]);
            3
        };
        let x = x.clamp(
            left + width / 2.,
            (left + w - width / 2.).max(left + width / 2.),
        );
        let y = y.clamp(
            top + height / 2.,
            (top + h - height / 2.).max(top + height / 2.),
        );
        let bar_y = y + (if above { 1. } else { -1. }) * (height - BASE.1) / 2.;
        Anchor {
            center: [x, bar_y],
            centered: self.locked[0] && side == 0.,
            dock: if self.locked[1] && (dock != 1 || above || height == BASE.1) {
                dock
            } else {
                0
            },
        }
    }
}
impl State {
    // Пояснение над диктовкой не входит в измеряемую область прокрутки.
    // Её размер при переходе Live → Result может вовсе не измениться.
    pub(super) fn note_height(&self) -> f32 {
        if !self.note.is_empty() && (self.page == Page::Live || !self.committed.is_empty()) {
            LINE
        } else {
            0.
        }
    }
    pub fn size(&self) -> (f32, f32) {
        match self.page {
            Page::Live | Page::Result => (super::LIVE.0, self.text_height + self.note_height()),
            p if p.preferences() => {
                let (w, mut h) = p.size();
                if self.idle_settings() {
                    h += match p {
                        Page::Keys => 138.,
                        Page::Choices => {
                            let n = self.installed_languages().count();
                            let auto = if n > 1 || n > 0 && self.config.lang == "auto" {
                                50.
                            } else {
                                0.
                            };
                            38. + auto + 34. * n.min(5) as f32
                        }
                        Page::Microphones => 44. + 34. * self.devices.len().min(4) as f32,
                        _ => 0.,
                    };
                    if self.access_needed() {
                        h += 62.;
                    }
                }
                (w, h.min((self.work[3] - 20.).max(240.)))
            }
            p => p.size(),
        }
    }
    pub fn frame(&self) -> [f32; 4] {
        let [x, y, w, h] = self.work;
        let (width, height) = self.size();
        // Окно из меню не наследует магнит и позицию окна диктовки.
        if self.page.preferences() {
            if let Some([cx, top, left, right]) = self.menu_anchor {
                return [
                    (cx - width / 2.)
                        .clamp(left + INSET, (right - width - INSET).max(left + INSET))
                        .round(),
                    top + 8.,
                    width,
                    height,
                ];
            }
            return [
                x + ((w - width) / 2.).max(0.).round(),
                y + ((h - height) / 2.).max(0.).round(),
                width,
                height,
            ];
        }
        let pos = self.config.position;
        let [cx, cy] = self.config.anchor.map(|a| a.resolve(self.work)).unwrap_or([
            x + match pos % 3 {
                0 => BASE.0 / 2. + 18.,
                1 => w / 2.,
                _ => w - BASE.0 / 2. - 18.,
            },
            y + if pos < 3 {
                BASE.1 / 2. + INSET
            } else {
                h - BASE.1 / 2. - INSET
            },
        ]);
        let mut left = cx - width / 2.;
        if let Some(a) = self.config.anchor {
            match a.dock {
                2 => left = x + INSET,
                3 => left = x + w - width - INSET,
                _ => {}
            }
        }
        let top = if pos < 3 {
            cy - BASE.1 / 2.
        } else {
            cy + BASE.1 / 2. - height
        };
        [
            left.clamp(x, (x + w - width).max(x)).round(),
            top.clamp(y, (y + h - height).max(y)).round(),
            width,
            height,
        ]
    }
    pub fn reposition(&mut self, tx: &mut Tx) {
        tx.instant();
        tx.set_window_frame(self.frame());
    }
    pub fn placement(&mut self, p: WindowPlacement, tx: &mut Tx) -> bool {
        if self.gesture.is_some() {
            return false;
        }
        let k = p.scale as f32;
        let Some(((x, y), (w, h))) = p.work_area else {
            return false;
        };
        let work = [x as f32 / k, y as f32 / k, w as f32 / k, h as f32 / k];
        if work == self.work && self.placed {
            return false;
        }
        self.work = work;
        self.placed = true;
        self.reposition(tx);
        true
    }
    pub fn drag(&mut self, d: &mut Drag, tx: &mut Tx) {
        if self.page.preferences() {
            return;
        }
        let sample = pointer();
        if d.phase == Phase::Down {
            let [x, y, w, h] = self.frame();
            self.gesture = Some(Gesture {
                offset: [sample[0] - x - w / 2., sample[1] - y - h / 2.],
                old: self.config.anchor,
                old_work: self.work,
                ..Gesture::default()
            });
            return;
        }
        let size = self.size();
        let Some(mut g) = self.gesture.take() else {
            return;
        };
        if d.cancelled() {
            self.config.anchor = g.old;
            self.work = g.old_work;
            self.reposition(tx);
            return;
        }
        g.moved |= d.dx.abs() + d.dy.abs() > 1.;
        if g.moved {
            self.work = [sample[2], sample[3], sample[4], sample[5]];
            let a = g.place(sample, size, self.config.position >= 3);
            self.config.anchor = Some(a);
            self.reposition(tx);
        }
        if d.phase != Phase::Up {
            self.gesture = Some(g);
        } else if g.moved {
            self.save();
        }
    }
    pub fn fit_text(&mut self, [_, _, width, h]: [f32; 4], tx: &mut Tx) {
        if !matches!(self.page, Page::Live | Page::Result) || width < 1. {
            return;
        }
        // Измеряем содержимое прокрутки, а не её ограниченное окно. При
        // исправлении гипотезы распознавания текст может стать и короче.
        let new = (h.ceil() + PADDING * 2. + CONTROLS + GAP).clamp(MIN_HEIGHT, MAX_HEIGHT);
        if (new - self.text_height).abs() >= 1. {
            self.text_height = new;
            self.reposition(tx);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn magnets_are_independent_and_have_hysteresis() {
        let mut g = Gesture::default();
        let mut at = |x, y| {
            g.place([x, y, -1440., 24., 1440., 876., -720., 0.], BASE, true)
                .center
        };
        assert_eq!(at(-711., 520.), [-720., 520.]);
        assert_eq!(at(-706., 857.), [-720., 865.]);
        assert_eq!(at(-698., 849.), [-698., 865.]);
        assert_eq!(at(-698., 840.), [-698., 840.]);
    }
    #[test]
    fn dock_on_left_or_right() {
        for (side, x, expected) in [(-1., 176., 178.), (1., 1318., 1322.)] {
            let a =
                Gesture::default().place([x, 500., 50., 25., 1400., 900., 750., side], BASE, true);
            assert_eq!(a.center, [expected, 500.]);
        }
    }
    #[test]
    fn expanded_window_uses_its_own_bottom_edge() {
        let a = Gesture::default().place(
            [785., 622., 0., 0., 1600., 900., 800., 0.],
            (496., 548.),
            true,
        );
        assert_eq!(a.center, [785., 865.]);
        assert_eq!(a.dock, 1);
        assert_eq!(a.resolve([0., 0., 1600., 950.]), [785., 915.]);
    }
}
