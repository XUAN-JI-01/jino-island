// Every material frame has sixteen uniform slots. Registrations use logical UI
// coordinates until the response exists, then project once into the capture tile.
use crate::anim::Spring;
use eframe::egui::{Context, Id, Pos2, Rect, Vec2};
use std::cell::RefCell;

const SLOTS: usize = 16;

/// Named UI actions are independent of their shader wire tags. Group by the native screen
/// that owns the action so adding a new action cannot renumber deployed materials.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ControlRole {
    Gear,
    NavL,
    NavR,
    Unclassified,
    Play,
    Prev,
    Next,
    Seek,
    Volume,
    IslandLyrics,
    Lyric,
    Focus,
    Rest,
    QuotaAdd,
    CalAdd,
    CalAllDay,
    CalCancel,
    CalDelete,
    CalReminder,
    CalSave,
    MailSetup,
}
impl ControlRole {
    /// ABI field ctl_spring[slot].w, consumed as an exactly representable integer in WGSL.
    const fn shader_tag(self) -> u8 {
        match self {
            Self::Gear => 1,
            Self::NavL => 8,
            Self::NavR => 9,
            Self::Unclassified => 0,
            Self::Play => 4,
            Self::Prev => 3,
            Self::Next => 5,
            Self::Seek => 10,
            Self::Volume => 6,
            Self::IslandLyrics => 7,
            Self::Lyric => 2,
            Self::Focus => 11,
            Self::Rest => 12,
            Self::QuotaAdd => 13,
            Self::CalAdd => 14,
            Self::CalAllDay => 15,
            Self::CalCancel => 18,
            Self::CalDelete => 17,
            Self::CalReminder => 16,
            Self::CalSave => 19,
            Self::MailSetup => 20,
        }
    }

    fn foreground(self) -> bool {
        matches!(
            self,
            Self::Gear
                | Self::Prev
                | Self::Play
                | Self::Next
                | Self::Volume
                | Self::Seek
                | Self::NavL
                | Self::NavR
        )
    }
}

#[derive(Clone, Copy)]
pub(super) struct Registration {
    id: Id,
    rect: Rect,
    radius: f32,
    role: ControlRole,
}

#[derive(Default)]
struct ScopeStack {
    layers: Vec<Vec<Registration>>,
    spare: Vec<Registration>,
}
thread_local! { static ACTIVE:RefCell<ScopeStack> = RefCell::default(); }

fn recycle(mut entries: Vec<Registration>) {
    entries.clear();
    ACTIVE.with_borrow_mut(|scope| {
        if entries.capacity() <= 128 && entries.capacity() > scope.spare.capacity() {
            scope.spare = entries;
        }
    });
}

struct Scope(bool);
impl Scope {
    fn start() -> Self {
        ACTIVE.with_borrow_mut(|stack| {
            let buffer = std::mem::take(&mut stack.spare);
            stack.layers.push(buffer);
        });
        Self(true)
    }
    fn take(mut self) -> Vec<Registration> {
        self.0 = false;
        ACTIVE.with_borrow_mut(|stack| stack.layers.pop().unwrap_or_default())
    }
}
impl Drop for Scope {
    fn drop(&mut self) {
        if self.0 {
            recycle(ACTIVE.with_borrow_mut(|stack| stack.layers.pop().unwrap_or_default()));
        }
    }
}

pub(super) fn collect<R>(draw: impl FnOnce() -> R) -> (R, Vec<Registration>) {
    let scope = Scope::start();
    let result = draw();
    (result, scope.take())
}

pub(crate) fn control(id: Id, rect: Rect, radius: f32, role: ControlRole) {
    if !rect.is_finite() || !rect.is_positive() {
        return;
    }
    ACTIVE.with_borrow_mut(|stack| {
        if let Some(entries) = stack.layers.last_mut() {
            let item = Registration {
                id,
                rect,
                radius,
                role,
            };
            match entries.iter_mut().find(|item| item.id == id) {
                Some(existing) => *existing = item,
                None => entries.push(item),
            }
        }
    });
}

#[derive(Default)]
pub(super) struct ControlFrame {
    pub(super) count: u32,
    pub(super) rects: [[f32; 4]; SLOTS],
    pub(super) shapes: [[f32; 4]; SLOTS],
    pub(super) springs: [[f32; 4]; SLOTS],
    pub(super) animating: bool,
}

#[derive(Clone, Default)]
struct Scales {
    pass: u64,
    items: [Option<(Id, f32)>; SLOTS],
}
fn scale_key() -> Id {
    Id::new("material-control-scales")
}
pub(crate) fn control_scale(ctx: &Context, id: Id) -> Option<f32> {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|data| {
        let cache = data.get_temp_mut_or_default::<Scales>(scale_key());
        if pass.saturating_sub(cache.pass) > 1 {
            return None;
        }
        cache
            .items
            .iter()
            .flatten()
            .find(|(key, _)| *key == id)
            .map(|(_, value)| *value)
    })
}

fn advance(s: &mut Spring, goal: f32, dt: f32, k: f32, z: f32) -> bool {
    s.target = goal;
    s.tune(k, z);
    s.step(dt);
    if s.settled(1.0) {
        s.snap(goal);
        false
    } else {
        true
    }
}

struct State {
    id: Id,
    axes: [Spring; 4],
    scrub: Option<Spring>,
}
impl State {
    fn new(id: Id) -> Self {
        Self {
            id,
            axes: [Spring::new(0.0, 300.0, 0.5); 4],
            scrub: None,
        }
    }
}
#[derive(Default)]
pub(super) struct Controls {
    states: Vec<State>,
}

#[derive(Clone, Copy)]
struct Tuning {
    factor: f32,
    damping: f32,
    dt: f32,
}
impl ControlFrame {
    fn pack(
        &mut self,
        entry: Registration,
        response: &eframe::egui::Response,
        state: &mut State,
        origin: Pos2,
        ppp: f32,
        tuning: Tuning,
    ) -> f32 {
        let active = response.enabled();
        let down = active && response.is_pointer_button_down_on();
        let hover = active && response.hovered();
        let seek = entry.role == ControlRole::Seek;
        let nudge = if down && !seek {
            response
                .interact_pointer_pos()
                .map(|p| {
                    ((p - entry.rect.center()) * 0.14).clamp(Vec2::splat(-3.0), Vec2::splat(3.0))
                })
                .unwrap_or_default()
        } else {
            Vec2::ZERO
        };
        let targets = [nudge.x, nudge.y, hover as u8 as f32, down as u8 as f32];
        for (axis, target) in state.axes.iter_mut().zip(targets) {
            self.animating |= advance(
                axis,
                target,
                tuning.dt,
                300.0 * tuning.factor,
                tuning.damping,
            );
        }
        let [dx, dy, hot, press] = state.axes.map(|axis| axis.pos);
        let (magnify, strength, compression) = if seek {
            let goal =
                (active && (down || response.clicked() || response.drag_stopped())) as u8 as f32;
            let spring = state
                .scrub
                .get_or_insert_with(|| Spring::new(0.0, 1000.0 * tuning.factor, 1.0));
            self.animating |= advance(spring, goal, tuning.dt, 1000.0 * tuning.factor, 1.0);
            let intensity = spring.pos.clamp(0.0, 1.0);
            (1.0 + 0.9 * intensity, intensity, 0.07)
        } else {
            (1.0, press.clamp(0.0, 1.0), 0.14)
        };
        let extent = entry.rect.size() * ppp * magnify;
        let corner = entry.rect.center().to_vec2() * ppp - origin.to_vec2() - 0.5 * extent;
        let radius = entry.radius.clamp(0.0, 0.5 * entry.rect.size().min_elem());
        let foreground = 1.0 + tuning.factor * compression * press.clamp(0.0, 1.3);
        let slot = self.count as usize;
        self.rects[slot] = [corner.x, corner.y, extent.x, extent.y];
        self.shapes[slot] = [
            radius * ppp * magnify,
            active as u8 as f32,
            hot.clamp(0.0, 1.0),
            strength,
        ];
        self.springs[slot] = [
            dx * ppp,
            dy * ppp,
            foreground,
            f32::from(entry.role.shader_tag()),
        ];
        self.count += 1;
        foreground
    }
}
impl Controls {
    pub(super) fn frame(
        &mut self,
        ctx: &Context,
        mut items: Vec<Registration>,
        ppp: f32,
        origin: Pos2,
        dt: f32,
        stiffness: f32,
        damping: f32,
    ) -> ControlFrame {
        let largest = |a: &Registration, b: &Registration| b.rect.area().total_cmp(&a.rect.area());
        if items.len() > SLOTS {
            items.sort_by(|a, b| {
                b.role
                    .foreground()
                    .cmp(&a.role.foreground())
                    .then_with(|| largest(a, b))
            });
            items.truncate(SLOTS);
        }
        items.sort_by(largest);
        self.states.retain(|s| items.iter().any(|r| r.id == s.id));
        let mut output = ControlFrame::default();
        let mut cache = Scales {
            pass: ctx.cumulative_pass_nr(),
            ..Default::default()
        };
        let tuning = Tuning {
            factor: stiffness.clamp(0.2, 3.0),
            damping: damping.clamp(0.1, 1.0),
            dt,
        };
        for entry in items.iter().copied() {
            let Some(response) = ctx.read_response(entry.id) else {
                continue;
            };
            let index = self
                .states
                .iter()
                .position(|s| s.id == entry.id)
                .unwrap_or_else(|| {
                    self.states.push(State::new(entry.id));
                    self.states.len() - 1
                });
            let slot = output.count as usize;
            let scale = output.pack(
                entry,
                &response,
                &mut self.states[index],
                origin,
                ppp,
                tuning,
            );
            cache.items[slot] = Some((entry.id, scale));
        }
        recycle(items);
        ctx.data_mut(|data| *data.get_temp_mut_or_default(scale_key()) = cache);
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2, CentralPanel, RawInput, Sense};

    #[test]
    fn deployed_shader_roles_keep_their_wire_values() {
        use ControlRole::*;
        let protocol = [
            Unclassified,
            Gear,
            Lyric,
            Prev,
            Play,
            Next,
            Volume,
            IslandLyrics,
            NavL,
            NavR,
            Seek,
            Focus,
            Rest,
            QuotaAdd,
            CalAdd,
            CalAllDay,
            CalReminder,
            CalDelete,
            CalCancel,
            CalSave,
            MailSetup,
        ];
        for (wire, role) in protocol.into_iter().enumerate() {
            assert_eq!(usize::from(role.shader_tag()), wire, "{role:?}");
        }
    }

    #[test]
    fn nested_registration_does_not_leak_and_duplicate_id_uses_final_geometry() {
        let id = Id::new("parent");
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(12.0));
        let (_, list) = collect(|| {
            control(id, rect, 2.0, ControlRole::Gear);
            let (_, child) = collect(|| control(id, rect, 3.0, ControlRole::Play));
            assert_eq!(child[0].radius, 3.0);
            control(id, rect, 4.0, ControlRole::Volume);
        });
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].radius, 4.0);
    }

    #[test]
    fn priority_controls_survive_uniform_limit_and_scale_expires() {
        let ctx = Context::default();
        let mut controls = Controls::default();
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let (_, items) = collect(|| {
                    for width in 1..=24 {
                        let rect = Rect::from_min_size(pos2(8.0, 6.0), vec2(width as f32, 3.0));
                        let id = Id::new(width);
                        let _ = ui.interact(rect, id, Sense::click());
                        control(
                            id,
                            rect,
                            2.0,
                            if width == 1 {
                                ControlRole::Seek
                            } else {
                                ControlRole::Lyric
                            },
                        );
                    }
                });
                let frame = controls.frame(ctx, items, 2.0, pos2(3.0, 1.0), 0.016, 1.0, 0.5);
                assert_eq!(frame.count, 16);
                assert_eq!(frame.rects[0], [13., 11., 48., 6.]);
                assert_eq!(frame.springs[15][3], 10.0);
                assert_eq!(control_scale(ctx, Id::new(1)), Some(1.0));
                assert_eq!(control_scale(ctx, Id::new(2)), None);
            });
        });
        let _ = ctx.run(RawInput::default(), |_| {});
        let _ = ctx.run(RawInput::default(), |_| {});
        assert_eq!(control_scale(&ctx, Id::new(1)), None);
    }
}
