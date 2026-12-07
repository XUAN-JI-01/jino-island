//! 常驻组件按实际占位排布，并在开关变化时连续补位。
use crate::anim::{smoothstep, Spring};
use smallvec::SmallVec;

pub(crate) const GROUP_GAP: f32 = 10.0;
pub(crate) const WEATHER_WIDTH: f32 = 38.0;

// The numbers are saved in the profile. Keeping the initial width next to each
// stable identifier avoids shifting a saved position when a new widget is added.
macro_rules! resident_slots {
    ($($name:ident = $id:literal => $width:expr),+ $(,)?) => {
        $(pub(crate) const $name: usize = $id;)+
        const WIDTHS: [f32; 15] = {
            let mut widths = [0.0; 15];
            $(widths[$id] = $width;)+
            widths
        };
    }
}
resident_slots! {
    CLOCK = 0 => 44.0, BATTERY = 1 => 20.0,
    QUOTA = 2 => 27.0, SECOND_QUOTA = 3 => 27.0, THIRD_QUOTA = 4 => 27.0,
    WEATHER = 5 => WEATHER_WIDTH, MUSIC = 6 => 14.0, FOCUS = 7 => crate::focus_bar::WIDTH,
    BELL = 8 => 20.0, PET = 9 => 34.0, PERFORMANCE = 10 => 0.0,
    BLUETOOTH = 11 => 0.0, AGENT_TITLE = 12 => 0.0, PAYROLL = 13 => 0.0,
    SECOND_WIRELESS = 14 => 0.0,
}

pub(crate) fn quota_slot(position: usize) -> usize {
    match position {
        0 => QUOTA,
        1 => SECOND_QUOTA,
        2 => THIRD_QUOTA,
        other => WIDTHS.len() + (other - 3),
    }
}

pub(crate) fn quota_position(slot: usize) -> Option<usize> {
    match slot {
        QUOTA => Some(0),
        SECOND_QUOTA => Some(1),
        THIRD_QUOTA => Some(2),
        i if i >= WIDTHS.len() => Some(i - WIDTHS.len() + 3),
        _ => None,
    }
}

pub(crate) const DEFAULT_ORDER: [usize; 9] = [
    BATTERY, PET, CLOCK, WEATHER, QUOTA, MUSIC, FOCUS, PERFORMANCE, BLUETOOTH,
];

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum ResidentItem {
    Builtin(usize),
    Account(String),
    Jimeng,
    Wireless(String),
    Plugin(String),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ResidentKey<'a> { Builtin(usize), Account(&'a str), Jimeng, Wireless(&'a str), Plugin(&'a str) }

impl ResidentKey<'_> {
    pub(crate) fn owned(self) -> ResidentItem { match self {
        Self::Builtin(s) => ResidentItem::Builtin(s), Self::Jimeng => ResidentItem::Jimeng,
        Self::Account(k) => ResidentItem::Account(k.into()), Self::Wireless(k) => ResidentItem::Wireless(k.into()),
        Self::Plugin(k) => ResidentItem::Plugin(k.into()),
    }}
    pub(crate) fn rank(self, saved: &[ResidentItem]) -> usize {
        let legacy = match self {
            Self::Account(_) | Self::Jimeng => Some(QUOTA),
            Self::Wireless(_) => Some(BLUETOOTH), _ => None,
        };
        let index = saved.iter().position(|item| item.as_key() == self)
            .or_else(|| legacy.and_then(|group| saved.iter().position(|item| item == &ResidentItem::Builtin(group))));
        index.map_or_else(|| saved.len().saturating_sub(1) * 2, |i| i * 2 + 1)
    }
}

impl ResidentItem {
    pub(crate) fn as_key(&self) -> ResidentKey<'_> { match self {
        Self::Builtin(s) => ResidentKey::Builtin(*s), Self::Jimeng => ResidentKey::Jimeng,
        Self::Account(k) => ResidentKey::Account(k), Self::Wireless(k) => ResidentKey::Wireless(k),
        Self::Plugin(k) => ResidentKey::Plugin(k),
    }}
    pub(crate) fn key(&self) -> String {
        match self {
            Self::Builtin(slot) => slot.to_string(),
            Self::Account(id) => format!("account:{id}"),
            Self::Jimeng => "jimeng".into(),
            Self::Wireless(id) => format!("wireless:{id}"),
            Self::Plugin(id) => format!("plugin:{id}"),
        }
    }

    /// A previous release can still use the relative positions of its nine built-in groups.
    pub(crate) fn legacy_order(entries: &[Self]) -> Vec<String> {
        let mut keys = Vec::new();
        for item in entries {
            let key = match item {
                Self::Builtin(slot) if DEFAULT_ORDER.contains(slot) => slot.to_string(),
                Self::Account(_) | Self::Jimeng => QUOTA.to_string(),
                Self::Wireless(_) => BLUETOOTH.to_string(),
                Self::Plugin(id) if !id.contains([',', '\r', '\n']) => item.key(),
                _ => continue,
            };
            if !keys.contains(&key) { keys.push(key); }
        }
        keys
    }

    pub(crate) fn parse_order(value: &str) -> Vec<Self> {
        if value.starts_with('[') {
            let Some(keys) = serde_json::from_str::<Vec<String>>(value).ok() else { return Vec::new() };
            let mut items = Vec::with_capacity(keys.len());
            for raw in keys {
                let parsed = match raw.split_once(':') {
                    Some(("account", key)) if !key.is_empty() => Self::Account(key.into()),
                    Some(("wireless", key)) if !key.is_empty() => Self::Wireless(key.into()),
                    Some(("plugin", key)) if !key.is_empty() => Self::Plugin(key.into()),
                    None if raw == "jimeng" => Self::Jimeng,
                    None => match raw.parse::<usize>() {
                        Ok(i) if DEFAULT_ORDER.contains(&i) || [BELL, AGENT_TITLE, PAYROLL].contains(&i) => Self::Builtin(i),
                        _ => continue,
                    },
                    _ => continue,
                };
                if !items.contains(&parsed) { items.push(parsed); }
            }
            return items;
        }
        fn decode(csv: &str) -> Option<Vec<ResidentItem>> {
            let mut result = Vec::with_capacity(DEFAULT_ORDER.len());
            let mut seen = 0u16;
            for field in csv.split(',') {
                if let Some(id) = field.strip_prefix("plugin:") {
                    if id.is_empty() || result.iter().any(|row| matches!(row, ResidentItem::Plugin(other) if other == id)) {
                        return None;
                    }
                    result.push(ResidentItem::Plugin(id.to_owned()));
                    continue;
                }
                let slot = field.parse::<usize>().ok()?;
                let bit = 1u16 << DEFAULT_ORDER.iter().position(|n| *n == slot)?;
                if seen & bit != 0 { return None; }
                seen |= bit;
                result.push(ResidentItem::Builtin(slot));
            }
            // Only the schema versions with six through eight built-ins need migration.
            let mut builtins = seen.count_ones();
            if (6..9).contains(&builtins) {
                for (introduced_after, slot) in [(6, WEATHER), (7, PERFORMANCE), (8, BLUETOOTH)] {
                    if builtins > introduced_after || result.contains(&ResidentItem::Builtin(slot)) { continue; }
                    let pos = if slot == WEATHER {
                        1 + result.iter().position(|row| *row == ResidentItem::Builtin(CLOCK))?
                    } else { result.len() };
                    result.insert(pos, ResidentItem::Builtin(slot));
                    builtins += 1;
                }
            }
            (builtins as usize == DEFAULT_ORDER.len()).then_some(result)
        }
        decode(value).unwrap_or_default()
    }
}

impl From<usize> for ResidentItem {
    fn from(slot: usize) -> Self { Self::Builtin(slot) }
}

pub(crate) fn animations_enabled() -> bool {
    #[cfg(windows)]
    {
        use std::sync::{atomic::{AtomicU64, Ordering}, OnceLock};
        use std::time::Instant;
        use windows::Win32::{Foundation::BOOL, UI::WindowsAndMessaging::*};

        // UI frames share a short cache so changing Windows' motion preference
        // takes effect while the app is running, without a Win32 query per frame.
        static START: OnceLock<Instant> = OnceLock::new();
        static CACHED: AtomicU64 = AtomicU64::new(0);
        let period = START.get_or_init(Instant::now).elapsed().as_secs() / 2 + 1;
        let cached = CACHED.load(Ordering::Relaxed);
        if cached >> 1 == period { return cached & 1 != 0; }
        let mut enabled = BOOL(1);
        let result = unsafe {
            SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0,
                Some((&mut enabled as *mut BOOL).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))
        };
        let value = result.is_err() || enabled.as_bool();
        CACHED.store((period << 1) | u64::from(value), Ordering::Relaxed);
        value
    }
    #[cfg(not(windows))]
    { true }
}

#[derive(Clone, Debug)]
pub(crate) struct Layout {
    pub width: f32,
    pub x: SmallVec<[Option<f32>; 16]>,
    pub widths: SmallVec<[f32; 16]>,
    quotas:usize,
}

impl Layout {
    pub fn new(battery:bool,quotas:usize,music:bool,focus:bool,bell:bool,pet:bool,weather:bool)->Self {
        let len = WIDTHS.len() + quotas.saturating_sub(3);
        let mut widths: SmallVec<[f32; 16]> = SmallVec::from_slice(&WIDTHS);
        widths.resize(len, 27.0);
        let mut x: SmallVec<[Option<f32>; 16]> = SmallVec::new();
        x.resize(len, None);
        let mut next = 16.0;
        let mut place = |slot: usize| {
            x[slot] = Some(next + widths[slot] * 0.5);
            next += widths[slot] + GROUP_GAP;
        };
        if battery { place(BATTERY); } else { (0..quotas).map(quota_slot).for_each(&mut place); }
        if pet { place(PET); }
        place(CLOCK);
        if weather { place(WEATHER); }
        if battery { (0..quotas).map(quota_slot).for_each(&mut place); }
        if music && !bell { place(MUSIC); }
        if focus { place(FOCUS); }
        if bell { place(BELL); }
        let width = next - GROUP_GAP + 16.0;
        for center in x.iter_mut().flatten() { *center -= width * 0.5; }
        Self { width: width.max(96.0), x, widths, quotas }
    }
    pub fn only_music(&mut self) {
        self.x.fill(None);
        self.x[MUSIC] = Some(0.0);
        self.width = self.widths[MUSIC] + 32.0;
    }

    /// 弹簧换位时让相邻常驻项先让开，再显示新露出的歌词。
    pub fn music_span(&self) -> Option<(f32, f32)> {
        let center = self.x[MUSIC]?;
        let half = self.widths[MUSIC] / 2.0;
        let (mut left, mut right) = (center - half, center + half);
        for (slot, other) in self.x.iter().enumerate() {
            if slot == MUSIC { continue; }
            if let Some(x) = *other {
                if x < center { left = left.max(x + self.widths[slot]/2.0 + 4.0); }
                else { right = right.min(x - self.widths[slot]/2.0 - 4.0); }
            }
        }
        (right > left).then_some((left, right))
    }

    pub fn add_performance(&mut self,width:f32) {
        self.append_slot(PERFORMANCE, width);
    }
    #[cfg(test)]
    pub fn append_bluetooth(&mut self,width:f32){
        self.append_slot(BLUETOOTH,width);
    }
    pub(crate) fn append_slot(&mut self,slot:usize,width:f32){
        let extra=width+GROUP_GAP;for x in self.x.iter_mut().flatten(){*x-=extra/2.0;}
        self.width+=extra;self.widths[slot]=width;self.x[slot]=Some(self.width/2.0-16.0-width/2.0);
    }
    #[cfg(test)]
    pub(crate) fn pinned_slots(&self) -> std::ops::Range<usize> {
        (WIDTHS.len() + self.quotas.saturating_sub(3))..self.x.len()
    }
    pub fn quota_slots(&self)->impl Iterator<Item=usize> { (0..self.quotas).map(quota_slot) }
    /// 把某个槽加宽 extra：其余槽对称让位并记入总宽。点数文字、时段时钟、天气温度共用。
    pub fn widen(&mut self,slot:usize,extra:f32){
        if extra>0.0{self.resize(slot,extra);}
    }
    fn resize(&mut self, slot: usize, extra: f32) {
        let Some(center) = self.x.get(slot).copied().flatten() else { return };
        if !extra.is_finite() || extra == 0.0 { return; }
        let half = extra * 0.5;
        for (index, other) in self.x.iter_mut().enumerate() {
            if index == slot { continue; }
            if let Some(pos) = other {
                *pos += if *pos < center { -half } else { half };
            }
        }
        self.widths[slot] += extra;
        self.width = (self.width + extra).max(96.0);
    }
    pub(crate) fn set_clock_width(&mut self,width:f32){
        self.resize(CLOCK,width-self.widths[CLOCK]);
    }
    pub(crate) fn set_quota_width(&mut self,position:usize,width:f32) {
        let slot=quota_slot(position);
        self.resize(slot,width-self.widths[slot]);
    }
    #[cfg(test)]
    pub fn balance_tail(&mut self,position:usize,extra:f32){self.widen(quota_slot(position),extra);}
    #[cfg(test)]
    pub fn widen_clock(&mut self, extra:f32) {self.widen(CLOCK,extra);}
    pub fn hide_clock(&mut self) {
        let Some(center)=self.x[CLOCK].take() else{return;};
        let removed=self.widths[CLOCK]+GROUP_GAP;
        self.width=(self.width-removed).max(96.0);
        for x in self.x.iter_mut().flatten() {*x+=if *x<center {removed/2.0}else{-removed/2.0};}
    }
    #[cfg(test)]
    pub fn reorder(&mut self,order:&[usize]) {
        if order.is_empty() { return; }
        let mut left = self.x.iter().zip(&self.widths)
            .filter_map(|(&center, &width)| center.map(|x| x - width * 0.5))
            .fold(f32::INFINITY, f32::min);
        if !left.is_finite() { return; }
        let tail = order.iter().rposition(|&slot| self.x.get(slot).is_some_and(Option::is_some));
        let split = tail.unwrap_or(order.len());
        for &slot in &order[..split] {
            self.position_group(slot, &mut left);
        }
        // Timers and other temporary items sit immediately before the chosen last item.
        for slot in [BELL, AGENT_TITLE, PAYROLL].into_iter().chain(self.pinned_slots()) {
            if !order.contains(&slot) { self.position_group(slot, &mut left); }
        }
        if let Some(index) = tail { self.position_group(order[index], &mut left); }
    }
    /// The supplied slots are individual visible items, including individual accounts and devices.
    pub(crate) fn place_individually(&mut self, order: &[usize]) {
        let mut left = self.x.iter().zip(&self.widths)
            .filter_map(|(x, w)| x.map(|p| p - *w * 0.5)).fold(f32::INFINITY, f32::min);
        for &slot in order {
            let w = self.widths[slot];
            self.x[slot] = Some(left + w * 0.5);
            left += w + GROUP_GAP;
        }
    }
    #[cfg(test)]
    fn position_group(&mut self, slot: usize, left: &mut f32) {
        if self.x.get(slot).copied().flatten().is_none() { return; }
        if slot != QUOTA {
            let width = self.widths[slot];
            self.x[slot] = Some(*left + 0.5 * width);
            *left += width + GROUP_GAP;
            return;
        }
        let mut start = f32::INFINITY;
        let mut end = f32::NEG_INFINITY;
        for index in self.quota_slots() {
            if let Some(x) = self.x[index] {
                let radius = self.widths[index] * 0.5;
                start = start.min(x - radius);
                end = end.max(x + radius);
            }
        }
        let shift = *left - start;
        for index in (0..self.quotas).map(quota_slot) {
            if let Some(center) = &mut self.x[index] { *center += shift; }
        }
        *left += end - start + GROUP_GAP;
    }
    /// 圆环换边经过时钟时，暂时淡出时钟，避免移动中相互遮挡。
    pub fn clearance(&self,slot:usize)->f32 {
        let Some(center) = self.x[slot] else { return 0.0 };
        let gap = self.nearest_edge(center, self.quota_slots()) + 13.5;
        let (hide, show) = if slot == CLOCK { (34.0, 44.0) } else { (22.0, 34.0) };
        smoothstep(hide, show, gap) * self.pet_clearance(slot)
    }
    /// 宽度切换和拖动排序期间，日期组也避让电量、天气等相邻组件。
    pub(crate) fn date_group_clearance(&self)->f32 {
        let Some(center) = self.x[CLOCK] else { return 0.0 };
        let neighbors = (0..self.x.len()).filter(|&index| index != CLOCK);
        smoothstep(1.0, 6.5, self.nearest_edge(center, neighbors) - self.widths[CLOCK] * 0.5)
    }
    fn nearest_edge(&self, center: f32, neighbors: impl Iterator<Item = usize>) -> f32 {
        neighbors.filter_map(|i| self.x[i].map(|other| (other-center).abs() - self.widths[i]*0.5))
            .fold(f32::INFINITY, f32::min)
    }
    pub fn pet_clearance(&self,slot:usize)->f32 {
        match (self.x[slot],self.x[PET]) {
            (Some(x),Some(pet))=>smoothstep(self.widths[slot]/2.0+14.0,self.widths[slot]/2.0+24.0,(x-pet).abs()),
            _=>1.0,
        }
    }
}

pub(crate) struct Motion {
    pub target: Layout,
    positions: SmallVec<[Spring; 16]>,
    center_offset: f32,
    initialized: bool,
}
impl Default for Motion {
    fn default() -> Self {
        Self { target: Layout::new(false, 0, false, false, false, false, false),
            positions: SmallVec::from_elem(Spring::new(0.0,360.0,0.76), WIDTHS.len()),
            center_offset: 0.0, initialized: false }
    }
}
impl Motion {
    pub fn step(&mut self,target:Layout,dt:f32,animate:bool,centered:bool) {
        self.positions.resize(target.x.len(), Spring::new(0.0,360.0,0.76));
        let mut bounds = f32::INFINITY..f32::NEG_INFINITY;
        let moving = animate && self.initialized;
        for (i, spring) in self.positions.iter_mut().enumerate() {
            let Some(destination) = target.x[i] else { continue };
            if moving && self.target.x.get(i).is_some_and(Option::is_some) {
                spring.target = destination;
                spring.step(dt);
            } else {
                spring.snap(destination);
            }
            if centered {
                let radius = target.widths[i] * 0.5;
                bounds.start = bounds.start.min(spring.pos - radius);
                bounds.end = bounds.end.max(spring.pos + radius);
            }
        }
        self.center_offset = if bounds.start <= bounds.end { (bounds.start + bounds.end)*0.5 } else { 0.0 };
        self.initialized = true;
        self.target = target;
    }
    pub fn current(&self)->Layout {
        let mut frame = self.target.clone();
        for (index, x) in frame.x.iter_mut().enumerate() {
            if let Some(center) = x { *center = self.position(index); }
        }
        frame
    }
    pub fn position(&self,slot:usize)->f32 {self.positions[slot].pos-self.center_offset}
    pub fn settled(&self)->bool {self.target.x.iter().enumerate().all(|(i,x)|x.is_none()||self.positions[i].settled(100.0))}
}

#[cfg(test)]
mod tests {

    #[test]
    fn bluetooth_slot_keeps_quotas_and_device_chips_separate(){
        for quotas in 0..=8 {
            let mut layout=Layout::new(true,quotas,true,false,false,true,true);
            layout.append_bluetooth(102.0);
            let mut boxes:Vec<_>=layout.x.iter().enumerate().filter_map(|(i,x)|x.map(|x|(x-layout.widths[i]/2.0,x+layout.widths[i]/2.0))).collect();
            boxes.sort_by(|a,b|a.0.total_cmp(&b.0));
            assert!(boxes.windows(2).all(|pair|pair[1].0-pair[0].1>=6.9));
            assert_eq!(layout.quota_slots().count(),quotas);
            assert!(boxes.last().unwrap().1<=layout.width/2.0-15.9);
        }
    }
    use super::*;
    #[test]
    fn date_group_resizes_clock_slot_without_overlapping_other_items(){
        for width in [31.0,105.0,162.0]{
            let mut layout=Layout::new(true,5,true,false,false,false,true);
            layout.reorder(&DEFAULT_ORDER);
            layout.set_clock_width(width);
            assert_eq!(layout.widths[CLOCK],width);
            assert_eq!(layout.date_group_clearance(),1.0);
            let mut boxes:Vec<_>=layout.x.iter().enumerate().filter_map(|(i,x)|x.map(|x|(x-layout.widths[i]/2.0,x+layout.widths[i]/2.0))).collect();
            boxes.sort_by(|a,b|a.0.total_cmp(&b.0));
            assert!(boxes.windows(2).all(|pair|pair[1].0-pair[0].1>=6.9));
        }
    }
    #[test]
    fn runtime_slots_respect_trailing_clock_and_group_extra_quota_accounts() {
        let mut layout = Layout::new(true,5,false,true,true,true,true);
        layout.append_slot(PAYROLL,60.0);
        layout.append_slot(AGENT_TITLE,80.0);
        layout.reorder(&[PET, QUOTA, PERFORMANCE, FOCUS, MUSIC, WEATHER, BATTERY, BLUETOOTH, CLOCK]);
        let clock = layout.x[CLOCK].unwrap() - layout.widths[CLOCK]/2.0;
        for (i, x) in layout.x.iter().enumerate().filter(|(i,_)| *i != CLOCK) {
            if let Some(x) = x { assert!(x+layout.widths[i]/2.0 < clock, "slot {i} crosses trailing clock"); }
        }
    }
    #[test]
    fn reordered_clock_stays_centered_at_minimum_width(){
        let mut layout=Layout::new(false,0,false,false,false,false,false);
        layout.reorder(&DEFAULT_ORDER);
        assert_eq!(layout.x[CLOCK],Some(0.0));
    }
    #[test]
    fn hidden_clock_closes_its_gap_in_custom_orders(){
        for reverse in [false,true] {for count in [0,5] {
            let mut order=DEFAULT_ORDER.to_vec();if reverse {order.reverse();}
            let mut layout=Layout::new(true,count,true,true,false,true,true);
            layout.reorder(&order);layout.widen_clock(64.0);
            let width=layout.width;let removed=layout.widths[CLOCK]+GROUP_GAP;
            layout.hide_clock();assert!(layout.x[CLOCK].is_none());
            assert_eq!(layout.width,(width-removed).max(96.0));
            let mut boxes:Vec<_>=layout.x.iter().enumerate().filter_map(|(i,x)|x.map(|x|(x-layout.widths[i]/2.0,x+layout.widths[i]/2.0))).collect();
            boxes.sort_by(|a,b|a.0.total_cmp(&b.0));
            assert!(boxes.windows(2).all(|p|p[1].0-p[0].1>=GROUP_GAP-0.1),"关闭时间后相邻组件不应重叠");
            let after=layout.x.clone();layout.hide_clock();assert_eq!(layout.x,after);
        }}
        let mut empty=Layout::new(false,0,false,false,false,false,false);
        empty.hide_clock();assert_eq!(empty.width,96.0);assert!(empty.x.iter().all(Option::is_none));
    }
    #[test]
    fn weather_can_be_reordered_independently_of_the_clock(){
        let order=[WEATHER,FOCUS,MUSIC,QUOTA,CLOCK,PET,BATTERY,PERFORMANCE,BLUETOOTH];
        for quotas in 0..=5 {for enabled in [false,true] {
            let mut layout=Layout::new(true,quotas,true,true,false,true,enabled);
            layout.reorder(&order);layout.widen(WEATHER,18.0);layout.widen_clock(40.0);
            let positions:Vec<_>=order.iter().filter_map(|slot|layout.x[*slot]).collect();
            assert!(positions.windows(2).all(|pair|pair[0]<pair[1]));
            let boxes:Vec<_>=order.iter().flat_map(|&slot|if slot==QUOTA{layout.quota_slots().collect()}else{vec![slot]}).filter_map(|slot|layout.x[slot].map(|x|(x-layout.widths[slot]/2.0,x+layout.widths[slot]/2.0))).collect();
            assert!(boxes.windows(2).all(|pair|pair[1].0-pair[0].1>=6.9),"排序和加宽后组件不能重叠");
        }}
    }
    #[test] fn deepseek_balance_follows_more_and_never_overlaps(){
        for order in [DEFAULT_ORDER,[FOCUS,MUSIC,QUOTA,CLOCK,WEATHER,PET,BATTERY,PERFORMANCE,BLUETOOTH]] {for quotas in 1..=6 {for battery in [false,true]{
            let mut layout=Layout::new(battery,quotas,true,true,false,true,false);layout.reorder(&order);layout.balance_tail(quotas-1,76.0);layout.widen_clock(40.0);
            let mut boxes:Vec<_>=layout.x.iter().enumerate().filter_map(|(i,x)|x.map(|x|{let width=layout.widths[i];(x-width/2.0,x+width/2.0)})).collect();boxes.sort_by(|a,b|a.0.total_cmp(&b.0));
            assert!(boxes.windows(2).all(|p|p[1].0-p[0].1>=GROUP_GAP-0.1));assert!(boxes.last().unwrap().1<=layout.width/2.0-15.9);
            assert!(layout.width<crate::app::WIN_W);
        }}}
    }
    #[test]
    fn clock_12h_keeps_components_separate_in_custom_orders(){
        for order in [DEFAULT_ORDER,[FOCUS,MUSIC,QUOTA,CLOCK,WEATHER,PET,BATTERY,PERFORMANCE,BLUETOOTH]] {
            for quotas in 0..=5 {
                let mut layout=Layout::new(true,quotas,true,true,false,true,false);
                layout.reorder(&order);layout.widen_clock(40.0);
                let mut boxes:Vec<_>=layout.x.iter().enumerate().filter_map(|(i,x)|x.map(|x|{
                    let width=layout.widths[i];
                    (x-width/2.0,x+width/2.0)
                })).collect();
                boxes.sort_by(|a,b|a.0.total_cmp(&b.0));
                assert!(boxes.windows(2).all(|p|p[1].0-p[0].1>=GROUP_GAP-0.1));
                assert!(boxes.first().unwrap().0>=-layout.width/2.0+15.9);
                assert!(boxes.last().unwrap().1<=layout.width/2.0-15.9);
            }
        }
    }
    #[test]
    fn custom_order_preserves_groups_and_hidden_positions(){
        let order=[FOCUS,MUSIC,QUOTA,CLOCK,WEATHER,PET,BATTERY,PERFORMANCE,BLUETOOTH];
        for battery in [false,true]{for count in 0..=5 {
            let mut layout=Layout::new(battery,count,true,true,false,true,false);
            let width=layout.width;layout.reorder(&order);
            assert_eq!(layout.width,width);
            let positions:Vec<_>=order.iter().filter_map(|i|layout.x[*i]).collect();
            assert!(positions.windows(2).all(|p|p[0]<p[1]));
            if count>1 {assert_eq!(layout.x[QUOTA+1].unwrap()-layout.x[QUOTA].unwrap(),layout.widths[QUOTA]+GROUP_GAP);}
            let mut boxes:Vec<_>=layout.x.iter().enumerate().filter_map(|(i,x)|x.map(|x|(x-layout.widths[i]/2.0,x+layout.widths[i]/2.0))).collect();
            boxes.sort_by(|a,b|a.0.total_cmp(&b.0));
            assert!(boxes.windows(2).all(|p|p[1].0-p[0].1>=GROUP_GAP-0.1));
        }}
    }
    #[test]
    fn every_component_combination_fits_without_overlaps(){
        for quotas in 0..=8 {for battery in [false,true] {for music in [false,true] {for focus in [false,true] {for bell in [false,true] {for pet in [false,true] {for weather in [false,true] {
            let layout=Layout::new(battery,quotas,music,focus,bell,pet,weather);
            let mut boxes:Vec<_>=layout.x.iter().enumerate().filter_map(|(i,x)|x.map(|x|(x-layout.widths[i]/2.0,x+layout.widths[i]/2.0))).collect();
            boxes.sort_by(|a,b|a.0.total_cmp(&b.0));
            assert_eq!(layout.quota_slots().count(),quotas);
            assert!(boxes.first().unwrap().0>=-layout.width/2.0+15.9);
            assert!(boxes.last().unwrap().1<=layout.width/2.0-15.9);
            assert!(boxes.windows(2).all(|pair|pair[1].0-pair[0].1>=6.9),"组件不能挤在一起：{layout:?}");
            assert_eq!(layout.clearance(CLOCK),1.0);
        }}}}}}}
    }
    #[test]
    fn performance_width_keeps_extra_quota_slots_separate(){
        let mask=crate::performance::Metric::ALL.into_iter().fold(0,|bits,m|bits|m.bit());
        for style in crate::performance::BarStyle::ALL {
            let mut layout=Layout::new(true,7,true,true,false,true,true);
            layout.add_performance(style.width(mask,&[]));
            let mut order=DEFAULT_ORDER;order.reverse();layout.reorder(&order);
            layout.balance_tail(6,58.0);layout.widen_clock(24.0);
            let mut boxes:Vec<_>=layout.x.iter().enumerate().filter_map(|(i,x)|x.map(|x|(x-layout.widths[i]/2.0,x+layout.widths[i]/2.0))).collect();
            boxes.sort_by(|a,b|a.0.total_cmp(&b.0));
            assert_eq!(boxes.len(),14);
            assert!(boxes.windows(2).all(|pair|pair[1].0-pair[0].1>=6.9));
            assert!(boxes.last().unwrap().1<=layout.width/2.0-15.9);
        }
    }
    #[test]
    fn weather_defaults_after_the_clock_and_preserves_custom_spacing(){
        for order in [DEFAULT_ORDER,[FOCUS,MUSIC,QUOTA,CLOCK,WEATHER,PET,BATTERY,PERFORMANCE,BLUETOOTH],[QUOTA,MUSIC,CLOCK,WEATHER,PET,FOCUS,BATTERY,PERFORMANCE,BLUETOOTH]] {
            for quotas in 0..=3 {for battery in [false,true] {
                let mut layout=Layout::new(battery,quotas,true,true,false,true,true);
                layout.reorder(&order);
                let (clock,weather)=match (layout.x[CLOCK],layout.x[WEATHER]) {(Some(c),Some(w))=>(c,w),_=>panic!("时钟与天气都应就位：{layout:?}")};
                assert!(weather>clock+22.0+6.9,"天气应紧跟时钟右侧：时钟 {clock}，天气 {weather}");
                // 相邻排列的时钟与天气保持标准组件间距。
                assert!((weather-clock-(38.0+44.0)/2.0-GROUP_GAP).abs()<0.01);
                let mut boxes:Vec<_>=layout.x.iter().enumerate().filter_map(|(i,x)|x.map(|x|(x-layout.widths[i]/2.0,x+layout.widths[i]/2.0))).collect();
                boxes.sort_by(|a,b|a.0.total_cmp(&b.0));
                assert!(boxes.windows(2).all(|p|p[1].0-p[0].1>=GROUP_GAP-0.1));
                assert!(boxes.last().unwrap().1<=layout.width/2.0-15.9);
                assert!(layout.clearance(WEATHER)>0.99,"天气与额度环不应对撞：{layout:?}");
            }}
        }
    }
    #[test]
    fn weather_chip_widens_symmetrically_without_overlaps(){
        let mut layout=Layout::new(true,3,true,true,false,true,true);
        let before=layout.x.clone();
        layout.widen(WEATHER,18.0);
        assert!((layout.widths[WEATHER]-56.0).abs()<0.01);
        for (slot,x) in layout.x.iter().enumerate() {
            match (slot,x) {
                (crate::bar_layout::WEATHER,Some(_))=>{},
                (_,Some(x))=>assert!((*x-before[slot].unwrap()).abs()>8.0,"其余槽位应被推开：{slot}"),
                (_,None)=>{},
            }
        }
        let mut boxes:Vec<_>=layout.x.iter().enumerate().filter_map(|(i,x)|x.map(|x|(x-layout.widths[i]/2.0,x+layout.widths[i]/2.0))).collect();
        boxes.sort_by(|a,b|a.0.total_cmp(&b.0));
        assert!(boxes.windows(2).all(|p|p[1].0-p[0].1>=GROUP_GAP-0.1));
        // 未就位的槽位调用 widen 应是空操作。
        let mut empty=Layout::new(true,0,true,true,false,true,false);
        let width=empty.width;empty.widen(WEATHER,20.0);
        assert_eq!(empty.width,width);
    }
    #[test]
    fn replacing_battery_moves_continuously_and_supports_an_instant_state(){
        let before=Layout::new(true,1,true,false,false,true,false);let after=Layout::new(false,1,true,false,false,true,false);
        let mut motion=Motion::default();motion.step(before.clone(),0.0,true,true);
        motion.step(after.clone(),1.0/60.0,true,true);let mid=motion.current().x[QUOTA].unwrap();
        assert!(mid<before.x[QUOTA].unwrap()&&mid>after.x[QUOTA].unwrap());
        for _ in 0..120 {motion.step(after.clone(),1.0/60.0,true,true);}
        assert!((motion.current().x[QUOTA].unwrap()-after.x[QUOTA].unwrap()).abs()<0.01);
        motion.step(before.clone(),1.0/60.0,false,true);assert_eq!(motion.current().x,before.x);
    }
}
