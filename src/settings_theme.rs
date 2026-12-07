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
        if at.elapsed()<std::time::Duration::from_secs(1){return colors;}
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
    ctx.data_mut(|d|d.insert_temp(id,(std::time::Instant::now(),colors)));
    colors
}
pub fn system_dark(ctx:&egui::Context)->bool{windows_colors(ctx).dark}
pub(crate) fn accent(ctx:&egui::Context)->Color32{
    let system=windows_colors(ctx);
    system.contrast.map_or_else(||system.accent(ctx.style().visuals.dark_mode),|c|c.highlight)
}

pub(crate) fn on_accent(ctx:&egui::Context)->Color32{
    if let Some(c)=windows_colors(ctx).contrast{return c.on_highlight;}
    // WCAG relative luminance selects readable text for any custom Windows accent.
    let linear=|v:u8|{let v=v as f32/255.0;if v<=0.04045{v/12.92}else{((v+0.055)/1.055).powf(2.4)}};
    let c=accent(ctx);
    let luminance=0.2126*linear(c.r())+0.7152*linear(c.g())+0.0722*linear(c.b());
    if luminance>0.179 {Color32::BLACK} else {Color32::WHITE}
}

/// WinUI's ARGB brush resources. Windows composites these sRGB channels over
/// their parent layer. Resolve them before passing them to egui, whose linear
/// alpha conversion would brighten a 5%-white dark card to a mid-grey panel.
/// https://github.com/microsoft/microsoft-ui-xaml/blob/a4e0218c82ab895523b28e6b3201015cac593bb7/controls/dev/CommonStyles/Common_themeresources_any.xaml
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
        let (dark,light):(u32,u32)=match self {
            Surface       => (0xff202020,0xfff3f3f3), // SolidBackgroundFillColorBase
            Card          => (0x0dffffff,0xb3ffffff), // CardBackgroundFillColorDefault
            CardBorder    => (0x19000000,0x0f000000), // CardStrokeColorDefault
            Control       => (0x0fffffff,0xb3ffffff), // ControlFillColorDefault
            HoveredControl=> (0x15ffffff,0x80f9f9f9), // ControlFillColorSecondary
            ControlBorder => (0x12ffffff,0x0f000000), // ControlStrokeColorDefault
            StrongControl => (0x8bffffff,0x72000000), // ControlStrongFillColorDefault
            Text          => (0xffffffff,0xe4000000), // TextFillColorPrimary
            SecondaryText => (0xc5ffffff,0x9e000000), // TextFillColorSecondary
            FocusOuter    => (0xffffffff,0xe4000000), // FocusStrokeColorOuter
            FocusInner    => (0xb3000000,0xb3ffffff), // FocusStrokeColorInner
        };
        let dark_mode=ctx.style().visuals.dark_mode;
        let base=if dark_mode{32}else{243};
        let card=if dark_mode{43}else{251};
        let parent=match self{Surface|Card=>base,_=>card};
        let [a,r,g,b]=if dark_mode{dark}else{light}.to_be_bytes();
        let channel=|v:u8|((u32::from(v)*u32::from(a)+parent*(255-u32::from(a))+127)/255) as u8;
        Color32::from_rgb(channel(r),channel(g),channel(b))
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

/// Fixed navigation backdrop. The single mesh has no timer or blur pass.
pub(crate) fn paint_sidebar(ui: &egui::Ui) {
    let bounds = ui.max_rect().expand2(egui::vec2(10.0, 12.0));
    let system = windows_colors(ui.ctx());
    if let Some(contrast) = system.contrast {
        ui.painter().rect_filled(bounds,0.0,contrast.surface);
        return;
    }
    let base: [f32;3] = if ui.visuals().dark_mode {
        [30.0,31.0,35.0]
    } else {
        [238.0,240.0,244.0]
    };
    let accent = system.accent(ui.visuals().dark_mode);
    let tint = [accent.r(),accent.g(),accent.b()];
    let mut mesh = egui::Mesh::default();
    const N: u32 = 6;
    for row in 0..=N {
        for col in 0..=N {
            let x = col as f32 / N as f32;
            let y = row as f32 / N as f32;
            let glow = (-1.15 * (x - 0.10).powi(2) - 1.70 * (y - 0.24).powi(2)).exp();
            let c = |i:usize| (base[i] + (tint[i] as f32 - base[i]) * 0.12 * glow) as u8;
            mesh.colored_vertex(bounds.lerp_inside(egui::vec2(x,y)), Color32::from_rgb(c(0),c(1),c(2)));
            if row > 0 && col > 0 {
                let d = row * (N + 1) + col;
                mesh.add_triangle(d - N - 2, d - N - 1, d);
                mesh.add_triangle(d - N - 2, d, d - 1);
            }
        }
    }
    ui.painter().with_clip_rect(bounds).add(egui::Shape::mesh(mesh));
}
