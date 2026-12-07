//! Shared capsule type ramp, foreground tokens, native font fallback and application mark.
mod fonts;
#[cfg(test)]
use eframe::egui::FontDefinitions;
use eframe::egui::{self, Color32, FontFamily, FontId};
use fonts::shared_fonts;
#[cfg(all(windows, test))]
use fonts::MappedFont;
use std::sync::{Arc, OnceLock};

const fn rgb(value: u32) -> Color32 {
    let [_, r, g, b] = value.to_be_bytes();
    Color32::from_rgb(r, g, b)
}
pub const RED: Color32 = rgb(0xf23046);
pub const RED_TOP: Color32 = rgb(0xfd685c);
pub const BLUE: Color32 = rgb(0x3eacf8);
pub const LINK: Color32 = rgb(0x0a84ff);
pub const LINK_SOFT: Color32 = rgb(0x5aa9ff);
pub const BLUE_DEEP: Color32 = rgb(0x0d4580);
pub const CYAN: Color32 = rgb(0x66dbff);
pub const SOFT_GREEN: Color32 = rgb(0x76c497);
pub const GREEN: Color32 = rgb(0x30d158);
pub const SIT_GREEN: Color32 = rgb(0x46c87d);
pub const CHARGE: Color32 = rgb(0x21eb54);
pub const GRAY: Color32 = rgb(0xb2b2ba);
pub const DIM: Color32 = rgb(0x8e8e99);
pub const BTN: Color32 = rgb(0x28282b);
pub const BTN_HOVER: Color32 = rgb(0x38383c);
pub const CARD: Color32 = rgb(0x161618);
pub const TRACK: Color32 = rgb(0x242427);
pub const ARROW_BG: Color32 = rgb(0x303033);
pub const WATER_TRACK: Color32 = rgb(0x0f2640);
pub const YELLOW: Color32 = rgb(0xffc43d);
pub const ORANGE: Color32 = rgb(0xff8a3d);
pub const WHITE: Color32 = Color32::WHITE;
pub fn alpha_blue(a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        BLUE.r(),
        BLUE.g(),
        BLUE.b(),
        (a * 255.).clamp(0., 255.) as u8,
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum W {
    Regular,
    Semibold,
    Bold,
}
pub fn font(size: f32, weight: W) -> FontId {
    let family = match weight {
        W::Bold => FontFamily::Name("bold".into()),
        W::Semibold => FontFamily::Name("semibold".into()),
        W::Regular => FontFamily::Proportional,
    };
    FontId::new(size, family)
}
pub mod size {
    pub const TINY: f32 = 10.;
    pub const SMALL: f32 = 11.;
    pub const BODY: f32 = 11.5;
    pub const RESIDENT_VALUE: f32 = 12.;
    pub const HERO: f32 = 29.;
    pub const DATE: f32 = 11.;
    pub const CLOCK: f32 = 12.5;
    pub const TITLE: f32 = 14.5;
    pub const PILL_CLOCK: f32 = 15.5;
}
pub fn load_fonts(ctx: &egui::Context) {
    ctx.options_mut(|o| {
        o.reduce_texture_memory = true;
        o.preload_font_glyphs = false;
    });
    ctx.set_fonts(shared_fonts().clone());
}
#[cfg(test)]
pub(crate) fn fonts_without_tibetan() -> FontDefinitions {
    let mut definitions = shared_fonts().clone();
    definitions
        .families
        .values_mut()
        .for_each(|fonts| fonts.retain(|font| font != "tibetan"));
    definitions
}
pub fn app_icon() -> Arc<egui::IconData> {
    static BRAND: OnceLock<Arc<egui::IconData>> = OnceLock::new();
    Arc::clone(BRAND.get_or_init(|| {
        let pixels = image::load_from_memory(include_bytes!("../assets/jino-mark.png"))
            .expect("无法读取内置程序图标")
            .thumbnail(128, 128)
            .into_rgba8();
        let (width, height) = pixels.dimensions();
        Arc::new(egui::IconData {
            width,
            height,
            rgba: pixels.into_raw(),
        })
    }))
}
#[cfg(test)]
mod tests {
    #[cfg(windows)]
    #[test]
    fn korean_titles_and_lyrics_have_glyphs_in_all_weights() {
        let ctx = eframe::egui::Context::default();
        super::load_fonts(&ctx);
        let _ = ctx.run(Default::default(), |ctx| {
            for weight in [super::W::Regular, super::W::Semibold, super::W::Bold] {
                let font = super::font(14.0, weight);
                for ch in "눈, 코, 입 향기로운 숨을 담은 너의 코 사랑해 眼鼻嘴 TAEYANG ㄱㄴㅏ"
                    .chars()
                    .filter(|c| !c.is_whitespace())
                {
                    assert!(
                        ctx.fonts(|f| f.has_glyph(&font, ch)),
                        "缺少字形：{ch}，字体：{font:?}"
                    );
                }
            }
        });
    }

    /// #200：维语歌词转换后用到的连写字形、藏文歌词，在三档字重下都要有字形（不能显示成方框）。
    #[cfg(windows)]
    #[test]
    fn uyghur_and_tibetan_lyrics_have_glyphs_in_all_weights() {
        let ctx = eframe::egui::Context::default();
        super::load_fonts(&ctx);
        // 覆盖维语全部字母：每个字母在词首、词中、词尾、独立各出现一次。
        let uyghur="سوي گۈ دىگەن شۇنداق بولامدۇ يايرىم سېنى سېغىندىم شۇنچە ئا ئە ب پ ت ج چ خ د ر ز ژ س ش غ ف ق ك گ ڭ ل م ن ھ و ۇ ۆ ۈ ۋ ې ى ي ئ لا بلا بەبە بۆبۆ بڭب بھب بېب بىب";
        let shown = crate::rtl_text::display(uyghur).into_owned();
        let tibetan = "བཀྲ་ཤིས་བདེ་ལེགས། སྐྱིད་པོ། གྲོགས་པོ། ཁྱེད་རང་།";
        let _ = ctx.run(Default::default(), |ctx| {
            for weight in [super::W::Regular, super::W::Semibold, super::W::Bold] {
                let font = super::font(14.0, weight);
                for ch in shown
                    .chars()
                    .chain(tibetan.chars())
                    .filter(|c| !c.is_whitespace())
                {
                    assert!(
                        ctx.fonts(|f| f.has_glyph(&font, ch)),
                        "缺少字形：U+{:04X}，字体：{font:?}",
                        ch as u32
                    );
                }
            }
        });
    }

    #[cfg(windows)]
    #[test]
    fn mapped_fonts_prevent_in_place_writes_and_keep_shared_reads() {
        let path = std::env::temp_dir().join(format!(
            "daozai-font-map-{}-{}.bin",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(&path, b"readonly font fixture").unwrap();
        let mapped = super::MappedFont::open(&path).unwrap();
        assert_eq!(&mapped.bytes[..], b"readonly font fixture");
        assert_eq!(std::fs::read(&path).unwrap(), b"readonly font fixture");
        assert!(
            std::fs::OpenOptions::new().write(true).open(&path).is_err(),
            "映射存活期间不能允许原地改写字体"
        );
        drop(mapped);
        std::fs::remove_file(path).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn system_font_bytes_use_read_only_file_mapping() {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn K32GetMappedFileNameW(
                process: *mut core::ffi::c_void,
                address: *const core::ffi::c_void,
                buffer: *mut u16,
                size: u32,
            ) -> u32;
        }
        let fonts = super::shared_fonts();
        let font = &fonts.font_data["cjk0"];
        let mut name = [0u16; 1024];
        let count = unsafe {
            K32GetMappedFileNameW(
                windows::Win32::System::Threading::GetCurrentProcess().0,
                font.font.as_ptr().cast(),
                name.as_mut_ptr(),
                name.len() as u32,
            )
        };
        assert!(
            count > 0,
            "中文字体仍占用完整的私有堆副本，没有复用系统字体文件页"
        );
        let name = String::from_utf16_lossy(&name[..count as usize]).to_lowercase();
        assert!(
            [".ttc", ".ttf", ".otf"]
                .iter()
                .any(|suffix| name.ends_with(suffix)),
            "映射必须来自实际字体文件"
        );
    }

    #[test]
    fn font_data_is_shared_across_contexts_without_owned_byte_copies() {
        let fonts = super::shared_fonts();
        assert!(
            fonts
                .font_data
                .values()
                .all(|font| matches!(font.font, std::borrow::Cow::Borrowed(_))),
            "字体不能在每个排版上下文中产生完整副本"
        );
        let cloned = fonts.clone();
        for (name, font) in &fonts.font_data {
            assert!(std::sync::Arc::ptr_eq(font, &cloned.font_data[name]));
        }
    }
}
