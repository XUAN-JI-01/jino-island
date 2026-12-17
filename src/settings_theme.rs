//! Shared Windows personalization for Settings and the Classic island.
use eframe::egui::{self,Color32};

#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum SettingsTheme { #[default] System, Light, Dark }
impl SettingsTheme {
    pub fn key(self)->&'static str {match self {Self::System=>"system",Self::Light=>"light",Self::Dark=>"dark"}}
    pub fn parse(value:&str)->Self {match value {"light"=>Self::Light,"dark"=>Self::Dark,_=>Self::System}}
    pub fn dark(self,system_dark:bool)->bool {match self {Self::System=>system_dark,Self::Light=>false,Self::Dark=>true}}
}

#[derive(Clone,Copy,Debug)]
pub(crate) struct ContrastColors {
    pub surface: Color32,
    pub text: Color32,
    pub highlight: Color32,
    pub on_highlight: Color32,
}
#[derive(Clone,Copy,Debug)]
pub(crate) struct WindowsColors {
    pub dark: bool,
    light_accent: Color32,
    dark_accent: Color32,
    pub contrast: Option<ContrastColors>,
    pub motion: bool,
}
impl Default for WindowsColors {
    fn default()->Self{Self{dark:true,light_accent:Color32::from_rgb(0,90,158),dark_accent:Color32::from_rgb(114,188,239),contrast:None,motion:true}}
}
impl WindowsColors {pub fn accent(self,dark:bool)->Color32{if dark{self.dark_accent}else{self.light_accent}}}
pub(crate) fn windows_colors(ctx:&egui::Context)->WindowsColors {
    let id=egui::Id::new("dabai-personalization");
    if let Some((at,colors))=ctx.data(|d|d.get_temp::<(std::time::Instant,WindowsColors)>(id)) {
        if at.elapsed()<std::time::Duration::from_millis(500){return colors;}
    }
    #[cfg(windows)]
    let dark={
        use windows::{core::w,Win32::System::Registry::*};
        let mut value=1u32;let mut size=4u32;
        unsafe { let _=RegGetValueW(HKEY_CURRENT_USER,w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),RRF_RT_REG_DWORD,None,Some((&mut value as *mut u32).cast()),Some(&mut size)); }
        value==0
    };
    #[cfg(not(windows))]
    let dark=ctx.input(|i|i.raw.system_theme)==Some(egui::Theme::Dark);
    let mut colors=WindowsColors{dark,..Default::default()};
    #[cfg(windows)]
    {
        use windows::{core::w,Win32::System::Registry::*};
        use windows::UI::ViewManagement::{AccessibilitySettings,UIColorType,UISettings};
        // The shell DWM value also works when WinRT activation is unavailable.
        let mut value=0u32;let mut size=4u32;
        if unsafe{RegGetValueW(HKEY_CURRENT_USER,w!("Software\\Microsoft\\Windows\\DWM"),w!("AccentColor"),RRF_RT_REG_DWORD,None,Some((&mut value as *mut u32).cast()),Some(&mut size))}.is_ok(){
            let [r,g,b,_]=value.to_le_bytes();
            let lighten=|v:u8|v.saturating_add(((255-v) as f32*0.22) as u8);
            colors.light_accent=Color32::from_rgb((r as f32*0.8) as u8,(g as f32*0.8) as u8,(b as f32*0.8) as u8);
            colors.dark_accent=Color32::from_rgb(lighten(r),lighten(g),lighten(b));
        }
        if let Ok(ui)=UISettings::new(){
            colors.motion=ui.AnimationsEnabled().unwrap_or(true);
            let read=|kind|ui.GetColorValue(kind).ok().map(|c|Color32::from_rgb(c.R,c.G,c.B));
            if let Some(c)=read(UIColorType::AccentDark1){colors.light_accent=c;}
            if let Some(c)=read(UIColorType::AccentLight1){colors.dark_accent=c;}
        }
        if AccessibilitySettings::new().and_then(|s|s.HighContrast()).unwrap_or(false) {
            use windows::Win32::Graphics::Gdi::{GetSysColor,COLOR_WINDOW,COLOR_WINDOWTEXT,COLOR_HIGHLIGHT,COLOR_HIGHLIGHTTEXT};
            let system=|id|{let [r,g,b,_]=unsafe{GetSysColor(id)}.to_le_bytes();Color32::from_rgb(r,g,b)};
            colors.contrast=Some(ContrastColors{surface:system(COLOR_WINDOW),text:system(COLOR_WINDOWTEXT),
                highlight:system(COLOR_HIGHLIGHT),on_highlight:system(COLOR_HIGHLIGHTTEXT)});
        }
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(500));
    ctx.data_mut(|d|d.insert_temp(id,(std::time::Instant::now(),colors)));
    colors
}
// The island may use a different surface from the settings window.
// Resolve its semantic colour once per pass, after choosing that surface.
pub(crate) fn bind_actions(ctx:&egui::Context,system:WindowsColors,dark:bool){
    let color=system.contrast.map_or_else(||system.accent(dark),|c|c.highlight);
    let id=egui::Id::new(("island-action",ctx.viewport_id()));
    ctx.data_mut(|d|d.insert_temp(id,(color,dark)));
}
pub(crate) fn action(ctx:&egui::Context)->Color32{
    let id=egui::Id::new(("island-action",ctx.viewport_id()));
    ctx.data(|d|d.get_temp::<(Color32,bool)>(id)).map(|pair|pair.0).unwrap_or_else(||accent(ctx))
}
pub(crate) fn light_controls(ctx:&egui::Context)->bool{
    let id=egui::Id::new(("island-action",ctx.viewport_id()));
    ctx.data(|d|d.get_temp::<(Color32,bool)>(id)).is_some_and(|pair|!pair.1)
}
#[cfg(test)]
pub(crate) fn preview_accent(ctx:&egui::Context,accent:Color32){
    let colors=WindowsColors{light_accent:accent,dark_accent:accent,..Default::default()};
    ctx.data_mut(|d|d.insert_temp(egui::Id::new("dabai-personalization"),(std::time::Instant::now(),colors)));
}
pub fn system_dark(ctx:&egui::Context)->bool{windows_colors(ctx).dark}
pub(crate) fn accent(ctx:&egui::Context)->Color32{
    let system=windows_colors(ctx);
    system.contrast.map_or_else(||system.accent(ctx.style().visuals.dark_mode),|c|c.highlight)
}

pub(crate) fn selection(ctx:&egui::Context)->Color32 {
    let system=windows_colors(ctx);
    if let Some(c)=system.contrast{return c.highlight;}
    let a=system.accent(ctx.style().visuals.dark_mode);
    let lum=crate::glass::rel_luminance([a.r(),a.g(),a.b()].map(|n|n as f32/255.));
    if lum<=0.175 {return a;}
    // Scale in linear sRGB so white text maintains at least 4.5:1 contrast.
    let adjust=|v:u8|{
        let s=v as f32/255.;
        let l=if s<=0.04045{s/12.92}else{((s+0.055)/1.055).powf(2.4)}*(0.175/lum);
        let srgb=if l<=0.0031308 {12.92*l}else{1.055*l.powf(1./2.4)-0.055};
        (srgb*255.).round() as u8
    };
    Color32::from_rgb(adjust(a.r()),adjust(a.g()),adjust(a.b()))
}

pub(crate) fn selected_ink(ctx:&egui::Context)->Color32 {
    windows_colors(ctx).contrast.map_or(Color32::WHITE,|c|c.on_highlight)
}
pub(crate) fn on_accent(ctx:&egui::Context)->Color32{
    if let Some(c)=windows_colors(ctx).contrast{return c.on_highlight;}
    // WCAG relative luminance selects readable text for any custom Windows accent.
    let linear=|v:u8|{let v=v as f32/255.0;if v<=0.04045{v/12.92}else{((v+0.055)/1.055).powf(2.4)}};
    let c=action(ctx);
    let luminance=0.2126*linear(c.r())+0.7152*linear(c.g())+0.0722*linear(c.b());
    if luminance>0.179 {Color32::BLACK} else {Color32::WHITE}
}

/// Neutral layers shared by settings pages and their embedded previews.
#[derive(Clone,Copy)]
pub(crate) enum Brush {
    Surface, Card, CardBorder, Control, HoveredControl, ControlBorder, StrongControl,
    Text, SecondaryText, FocusOuter, FocusInner,
}

impl Brush {
    pub(crate) fn get(self, ctx:&egui::Context)->Color32 {
        use Brush::*;
        let system=windows_colors(ctx);
        if let Some(c)=system.contrast {
            return match self {
                Surface|Card|Control|HoveredControl|FocusInner => c.surface,
                CardBorder|ControlBorder|StrongControl|Text|SecondaryText|FocusOuter => c.text,
            };
        }
        let (dark,light)=match self {
            Surface => (0x101216,0xf3f5fa),
            Card => (0x1a1e25,0xffffff),
            CardBorder => (0x282e38,0xe2e6ef),
            Control => (0x252b35,0xf1f4f9),
            HoveredControl => (0x333c49,0xe6ecf6),
            ControlBorder => (0x363e4b,0xd9dfeb),
            StrongControl => (0x99a5b9,0x707b8e),
            Text => (0xf5f7fc,0x151c29),
            SecondaryText => (0xafb8c8,0x566379),
            FocusOuter => (0xffffff,0x000000),
            FocusInner => (0x000000,0xffffff),
        };
        let rgb:u32=if ctx.style().visuals.dark_mode{dark}else{light};
        Color32::from_rgb((rgb>>16) as u8,(rgb>>8) as u8,rgb as u8)
    }
}

pub fn color(ctx:&egui::Context,dark:Color32,light:Color32)->Color32 {
    // Legacy settings controls pass their dark/light pairs. In a Windows contrast
    // theme foreground colors lighten in the dark variant, surfaces darken.
    if ctx.viewport_id()==egui::ViewportId::from_hash_of("daozai-settings") {
        if let Some(c)=windows_colors(ctx).contrast {
            return if egui::Rgba::from(dark).intensity()>egui::Rgba::from(light).intensity(){c.text}else{c.surface};
        }
    }
    if ctx.style().visuals.dark_mode {dark}else{light}
}

pub(crate) fn paint_sidebar(ui: &egui::Ui) {
    let bounds=ui.max_rect().expand2(egui::vec2(10.,12.));
    ui.painter().rect_filled(bounds,0.,Brush::Surface.get(ui.ctx()));
    ui.painter().vline(bounds.right()-0.5,bounds.y_range(),(1.,Brush::CardBorder.get(ui.ctx())));
}
