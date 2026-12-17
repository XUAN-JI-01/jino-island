//! Calendar and agenda presentation for the expanded card.
#[cfg(all(windows, feature = "sdk-material"))]
use crate::material::ControlRole;
use crate::{
    app::{App, Cmd, Env, CALENDAR_PAGE, CALENDAR_H},
    calendar, mail,
    paint::{self, Card, H},
    theme::{self, W},
};
use chrono::{Datelike, NaiveDate};
use eframe::egui::{self, Color32};
mod agenda;
mod day;
mod entries;
mod grid;
mod navigation;
use entries::{
    calendar_now, calendar_today, entry_key, event_day, event_days, event_status, event_time,
    featured_index, short_weekday,
};
pub(crate) use entries::{has_ended, marker_colors, Entry, Source, State};
pub(crate) const CALENDAR_ACCENT: Color32 = Color32::from_rgb(82, 162, 255);
const DAY_ROWS: usize = 4;
const AGENDA_ROWS: usize = 7;
const AGENDA_TOP: f32 = 53.;
const AGENDA_ROW_H: f32 = 22.;

pub(crate) fn source_icon(c: &Card, source: Source<'_>, x: f32, y: f32, size: f32) {
    use calendar::Provider::*;
    let (asset, colored) = match source {
        Source::Mail(_) => (egui::include_image!("../assets/calendar/mail.svg"), true),
        Source::Calendar(Some(Feishu)) => {
            (egui::include_image!("../assets/calendar/feishu.svg"), true)
        }
        Source::Calendar(Some(WeCom)) => {
            (egui::include_image!("../assets/calendar/wecom.svg"), true)
        }
        Source::Calendar(Some(DingTalk)) => (
            egui::include_image!("../assets/calendar/dingtalk.svg"),
            true,
        ),
        _ => (
            egui::include_image!("../assets/settings-icons/calendar-days.svg"),
            false,
        ),
    };
    let bounds = c.rect(x, y, size, size);
    let destination = if source == Source::Calendar(Some(DingTalk)) {
        c.fill(
            x,
            y,
            size,
            size,
            size * (5. / 24.),
            Color32::from_rgb(0, 127, 255),
        );
        bounds.shrink(bounds.width() / 10.)
    } else {
        bounds
    };
    let egui::ImageSource::Bytes { uri, bytes } = asset else {
        return;
    };
    let ctx = c.ui.ctx();
    let dimension = (destination.width() * ctx.pixels_per_point()).ceil() as u32;
    let image = egui::Image::from_bytes(format!("{uri}/{dimension}.svg"), bytes)
        .fit_to_exact_size(destination.size());
    if let Ok(egui::load::TexturePoll::Ready { texture }) =
        image.load_for_size(ctx, destination.size())
    {
        if colored {
            crate::skin_paint::mark_colored(texture.id);
        }
        c.painter.image(
            texture.id,
            destination,
            egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::splat(1.)),
            if colored {
                Color32::WHITE
            } else {
                source.color()
            },
        );
    }
}
impl App {
    pub(crate) fn page_calendar(&mut self, body: &Card, header: &Card, env: &Env) {
        let today = calendar_today(env);
        if self.calendar_header(header, today) {
            return;
        }

        let now = calendar_now(env);
        if self.calendar.agenda {
            let current = calendar::month_start(today);
            if body.live && self.calendar.view.month < current {
                self.show_calendar_agenda(current);
            }
            self.sync_caption(body,Color32::from_gray(154));
            self.agenda_panel(body, today, now);
        } else {
            self.month_grid_panel(body, today);
            let left=body.shifted(-143.,0.);
            self.paint_day(&left, env, now, today);
            self.sync_caption(&body.shifted(-4.,154.),theme::GRAY);
        }
    }
}
#[cfg(test)]
mod tests;
