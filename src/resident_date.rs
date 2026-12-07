//! One calendar label feeds the horizontal capsule, vertical dock and settings preview.
use crate::{
    lunar_calendar::{self, LunarDate},
    model::ResidentDate,
    paint::{self, Card, H},
    theme::{self, W},
};
use chrono::{Datelike, NaiveDate};
use eframe::egui::{Color32, Context};
use std::{cell::RefCell, rc::Rc};

struct Civil {
    label: String,
    short: String,
}
struct Labels {
    civil: Option<Civil>,
    lunar: Option<LunarDate>,
}
pub(crate) struct ResidentDay(Rc<Labels>);
struct CachedDay {
    date: NaiveDate,
    mode: ResidentDate,
    english: bool,
    label: Option<Rc<Labels>>,
}
thread_local! {
    static LAST: RefCell<Option<CachedDay>> = const { RefCell::new(None) };
}
#[derive(Clone, Copy)]
struct Face {
    size: f32,
    weight: W,
    ink: Color32,
}
const FULL: Face = Face {
    size: 12.,
    weight: W::Semibold,
    ink: theme::WHITE,
};
const DATE: Face = Face { size: 9., ..FULL };
const LUNAR: Face = Face {
    size: 7.8,
    weight: W::Regular,
    ink: Color32::from_rgb(190, 191, 200),
};
const TERM_FILL: Color32 = Color32::from_rgb(27, 45, 63);
const CLOCK_GAP: f32 = 12.;

impl Face {
    fn paint(self, c: &Card, x: f32, y: f32, text: &str, align: H) {
        c.centered_text(x, y, text, self.size, self.weight, self.ink, align);
    }
    fn fit(self, c: &Card, text: &str, max: f32) -> Self {
        let width = c.text_w(text, self.size, self.weight);
        if width > max {
            Self {
                size: self.size * max / width,
                ..self
            }
        } else {
            self
        }
    }
}
impl ResidentDay {
    pub(crate) fn new(mode: ResidentDate, date: NaiveDate) -> Option<Self> {
        if mode == ResidentDate::Off {
            return None;
        }
        let english = crate::locale::is_english();
        LAST.with_borrow_mut(|cache| {
            if let Some(previous) = cache {
                if previous.date == date && previous.mode == mode && previous.english == english {
                    return previous.label.as_ref().map(|label| Self(Rc::clone(label)));
                }
            }
            let civil = (mode != ResidentDate::LunarOnly).then(|| Civil {
                label: date.format(crate::tr!("%-m月%-d日", "%b %-d")).to_string(),
                short: format!("{}/{}", date.month(), date.day()),
            });
            let lunar = if mode == ResidentDate::Gregorian {
                None
            } else {
                lunar_calendar::for_date(date)
            };
            let label =
                (civil.is_some() || lunar.is_some()).then(|| Rc::new(Labels { civil, lunar }));
            *cache = Some(CachedDay {
                date,
                mode,
                english,
                label: label.clone(),
            });
            label.map(Self)
        })
    }
    fn combined(&self) -> bool {
        self.0.civil.is_some() && self.0.lunar.is_some()
    }
    fn styles(&self) -> (Face, Face, Face) {
        if self.combined() {
            (DATE, LUNAR, Face { size: 7., ..FULL })
        } else {
            (FULL, FULL, Face { size: 8.5, ..FULL })
        }
    }
    pub(crate) fn group_width(&self, ctx: &Context, clock: Option<&str>) -> f32 {
        let (civil, lunar, term) = self.styles();
        let date = ctx.fonts(|fonts| {
            let measure = |s: &str, f: Face| {
                fonts
                    .layout_no_wrap(s.to_owned(), theme::font(f.size, f.weight), theme::WHITE)
                    .size()
                    .x
            };
            let first = self
                .0
                .civil
                .as_ref()
                .map_or(0., |v| measure(&v.label, civil));
            let second = self.0.lunar.as_ref().map_or(0., |v| {
                measure(&v.label, lunar) + v.solar_term.map_or(0., |s| 9. + measure(s, term))
            });
            first.max(second)
        });
        date + clock.map_or(0., |s| paint::resident_clock_width(ctx, s) + CLOCK_GAP)
    }
    pub(crate) fn draw_group(&self, c: &Card, center: f32, clock: Option<&str>) {
        let start = center - self.group_width(c.ui.ctx(), clock) / 2.;
        if let Some(text) = clock {
            paint::resident_clock(c, start, paint::RESIDENT_CENTER_Y, text);
        }
        self.draw_after_clock(c, start, clock);
    }
    pub(crate) fn draw_after_clock(&self, c: &Card, start: f32, clock: Option<&str>) {
        let x = clock.map_or(start, |time| {
            let edge = start + paint::resident_clock_width(c.ui.ctx(), time);
            c.seg(
                (edge + 6., 7.),
                (edge + 6., 23.),
                0.6,
                Color32::from_gray(68),
            );
            edge + CLOCK_GAP
        });
        let (civil, lunar, term) = self.styles();
        let pair = self.combined();
        if let Some(label) = &self.0.civil {
            civil.paint(c, x, if pair { 9.5 } else { 15. }, &label.label, H::Left);
        }
        if let Some(label) = &self.0.lunar {
            let y = if pair { 20.5 } else { 15. };
            lunar.paint(c, x, y, &label.label, H::Left);
            if let Some(word) = label.solar_term {
                let left = x + c.text_w(&label.label, lunar.size, lunar.weight) + 3.;
                let width = c.text_w(word, term.size, term.weight) + 6.;
                draw_term(c, left + width / 2., y, word, term, width);
            }
        }
    }
    pub(crate) fn draw_side(&self, c: &Card, x: f32, center: f32) {
        let (civil, lunar, term) = self.styles();
        let mut rows = [None; 5];
        let mut count = 0;
        let mut add = |label, style, badge| {
            rows[count] = Some((label, style, badge));
            count += 1;
        };
        if let Some(value) = &self.0.civil {
            add(value.short.as_str(), civil, false);
        }
        let english = crate::locale::is_english();
        if let Some(value) = &self.0.lunar {
            let word = value.label.as_str();
            let parts = if c.text_w(word, lunar.size, lunar.weight) <= 30. {
                None
            } else if english {
                word.split_once(' ')
            } else {
                word.find('月')
                    .map(|end| word.split_at(end + '月'.len_utf8()))
            };
            let (head, tail) = parts.unwrap_or((word, ""));
            add(head, lunar, false);
            if !tail.is_empty() {
                add(tail, lunar, false);
            }
            if let Some(name) = value.solar_term {
                let split = if english && c.text_w(name, term.size, term.weight) > 24. {
                    name.rsplit_once(' ')
                } else {
                    None
                };
                let (head, tail) = split.unwrap_or((name, ""));
                add(head, term, true);
                if !tail.is_empty() {
                    add(tail, term, true);
                }
            }
        }
        let step = if self.combined() {
            10.
        } else if english {
            11.
        } else {
            13.
        };
        let top = center - step * (count.saturating_sub(1) as f32) / 2.;
        for (i, (word, face, badge)) in rows.into_iter().flatten().enumerate() {
            let y = top + i as f32 * step;
            let style = face.fit(c, word, if badge { 24. } else { 30. });
            if badge {
                draw_term(
                    c,
                    x,
                    y,
                    word,
                    style,
                    c.text_w(word, style.size, style.weight) + 6.,
                );
            } else {
                style.paint(c, x, y, word, H::Center);
            }
        }
    }
}
fn draw_term(c: &Card, x: f32, y: f32, word: &str, style: Face, width: f32) {
    let h = style.size + 1.8;
    c.fill(x - width / 2., y - h / 2., width, h, 3., TERM_FILL);
    style.paint(c, x, y, word, H::Center);
}
