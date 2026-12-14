use eframe::egui::{FontData, FontDefinitions, FontFamily};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};
type Candidates = &'static [(&'static str, u32)];
const LATIN: [Candidates; 3] = [
    &[("segoeui.ttf", 0), ("selawk.ttf", 0)],
    &[("seguisb.ttf", 0), ("selawksb.ttf", 0), ("segoeuib.ttf", 0)],
    &[("segoeuib.ttf", 0), ("selawkb.ttf", 0)],
];
const HAN: [Candidates; 3] = [
    &[
        ("msyh.ttc", 1),
        ("NotoSansSC-Regular.otf", 0),
        ("NotoSansCJK-Regular.ttc", 2),
    ],
    &[
        ("msyhbd.ttc", 1),
        ("NotoSansSC-Medium.otf", 0),
        ("NotoSansCJK-Medium.ttc", 2),
    ],
    &[
        ("msyhbd.ttc", 1),
        ("NotoSansSC-Bold.otf", 0),
        ("NotoSansCJK-Bold.ttc", 2),
    ],
];
const HANGUL: [Candidates; 2] = [
    &[
        ("malgun.ttf", 0),
        ("NotoSansKR-Regular.otf", 0),
        ("NotoSansCJK-Regular.ttc", 1),
    ],
    &[
        ("malgunbd.ttf", 0),
        ("malgun.ttf", 0),
        ("NotoSansKR-Bold.otf", 0),
        ("NotoSansCJK-Bold.ttc", 1),
    ],
];
const TIBET: Candidates = &[
    ("himalaya.ttf", 0),
    ("NotoSerifTibetan-Regular.ttf", 0),
    ("NotoSansTibetan-Regular.ttf", 0),
];
const ICONS: Candidates = &[("SegoeIcons.ttf", 0), ("segmdl2.ttf", 0)];

#[cfg(windows)]
pub(super) struct MappedFont {
    pub(super) bytes: memmap2::Mmap,
    _read_lock: fs::File,
}
#[cfg(windows)]
impl MappedFont {
    pub(super) fn open(path: &Path) -> std::io::Result<Self> {
        use std::os::windows::fs::OpenOptionsExt;
        use windows::Win32::Storage::FileSystem::{FILE_SHARE_DELETE, FILE_SHARE_READ};
        let _read_lock = fs::OpenOptions::new()
            .share_mode((FILE_SHARE_READ | FILE_SHARE_DELETE).0)
            .read(true)
            .open(path)?;
        // The read handle denies writers while allowing a newly installed version to replace the directory entry.
        let bytes = unsafe { memmap2::MmapOptions::new().map(&_read_lock)? };
        Ok(Self { bytes, _read_lock })
    }
}
enum Contents {
    #[cfg(windows)]
    Mapped(MappedFont),
    Bytes(Box<[u8]>),
}
impl Contents {
    fn load(path: &Path) -> Option<Self> {
        #[cfg(windows)]
        if let Ok(mapped) = MappedFont::open(path) {
            return Some(Self::Mapped(mapped));
        }
        Some(Self::Bytes(fs::read(path).ok()?.into_boxed_slice()))
    }
    fn bytes(&self) -> &[u8] {
        match self {
            Self::Bytes(bytes) => bytes,
            #[cfg(windows)]
            Self::Mapped(mapped) => &mapped.bytes,
        }
    }
}
#[derive(Default)]
struct Catalog {
    files: BTreeMap<PathBuf, Contents>,
    faces: BTreeMap<String, (PathBuf, u32)>,
}
impl Catalog {
    fn discover() -> Self {
        let mut catalog = Self::default();
        let mut directories = Vec::new();
        directories.extend(std::env::var_os("DAOZAI_FONT_DIR").map(PathBuf::from));
        directories.extend(
            std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(|p| p.join("fonts"))),
        );
        directories.push("assets/fonts".into());
        let system = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| r"C:\Windows".into());
        directories.push(system.join("Fonts"));
        if let Some(user) = std::env::var_os("LOCALAPPDATA") {
            directories.push(PathBuf::from(user).join("Microsoft/Windows/Fonts"));
        }
        directories.extend(
            [
                "/usr/share/fonts/google-noto-cjk",
                "/usr/share/fonts/opentype/noto",
                "/usr/share/fonts/noto-cjk",
                "/usr/share/fonts/truetype",
            ]
            .map(PathBuf::from),
        );
        let mut add = |key: String, choices: Candidates| {
            for &(name, index) in choices {
                for directory in &directories {
                    let path = directory.join(name);
                    if !path.is_file() {
                        continue;
                    }
                    if !catalog.files.contains_key(&path) {
                        let Some(data) = Contents::load(&path) else {
                            continue;
                        };
                        catalog.files.insert(path.clone(), data);
                    }
                    catalog.faces.insert(key, (path, index));
                    return;
                }
            }
        };
        add("windows-ui-symbols".into(), ICONS);
        add("tibetan".into(), TIBET);
        add("symbols".into(), &[("seguisym.ttf", 0)]);
        add(
            "supplementary-han".into(),
            &[("simsunb.ttf", 0), ("MingLiUb.ttc", 0)],
        );
        add("scripts".into(), &[("Nirmala.ttf", 0)]);
        add("south-east".into(), &[("LeelawUI.ttf", 0)]);
        for i in 0..3 {
            add(format!("latin{i}"), LATIN[i]);
            add(format!("cjk{i}"), HAN[i]);
            add(format!("korean{i}"), HANGUL[usize::from(i != 0)]);
        }
        catalog
    }
    fn install(&'static self) -> FontDefinitions {
        let mut definitions = FontDefinitions::default();
        // Static PE sections are file-backed. Every viewport shares these unmodified
        // bytes. No filesystem probes, extraction or system font installation.
        for (key, data) in [
            (
                "jino-yi",
                include_bytes!("../../assets/fonts/NotoSansYi-Regular.ttf").as_slice(),
            ),
            (
                "jino-han-regular",
                include_bytes!("../../assets/fonts/SourceHanSansCN-Regular.otf").as_slice(),
            ),
            (
                "jino-han",
                include_bytes!("../../assets/fonts/SourceHanSansCN-Medium.otf").as_slice(),
            ),
            (
                "jino-han-bold",
                include_bytes!("../../assets/fonts/SourceHanSansCN-Bold.otf").as_slice(),
            ),
            (
                "jino-digits",
                include_bytes!("../../assets/fonts/HarmonyOS_Sans_SC_Medium.ttf").as_slice(),
            ),
            (
                "jino-digits-bold",
                include_bytes!("../../assets/fonts/HarmonyOS_Sans_SC_Bold.ttf").as_slice(),
            ),
        ] {
            definitions
                .font_data
                .insert(key.into(), Arc::new(FontData::from_static(data)));
        }
        // Share the original files between weights and viewports. The common CN
        // face remains first. Glyph lookup only falls through on an actual miss.
        let scripts = [
            (
                "NotoSansKR",
                include_bytes!("../../assets/fonts/NotoSansKR-Regular.otf").as_slice(),
            ),
            (
                "NotoSansJP",
                include_bytes!("../../assets/fonts/NotoSansJP-Regular.otf").as_slice(),
            ),
            (
                "NotoSansHK",
                include_bytes!("../../assets/fonts/NotoSansHK-Regular.otf").as_slice(),
            ),
            (
                "NotoSerifTibetan",
                include_bytes!("../../assets/fonts/NotoSerifTibetan-Regular.ttf").as_slice(),
            ),
            (
                "NotoNaskhArabic",
                include_bytes!("../../assets/fonts/NotoNaskhArabic-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansThai",
                include_bytes!("../../assets/fonts/NotoSansThai-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansMongolian",
                include_bytes!("../../assets/fonts/NotoSansMongolian-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansArmenian",
                include_bytes!("../../assets/fonts/NotoSansArmenian-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansBalinese",
                include_bytes!("../../assets/fonts/NotoSansBalinese-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansBengali",
                include_bytes!("../../assets/fonts/NotoSansBengali-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansBuginese",
                include_bytes!("../../assets/fonts/NotoSansBuginese-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansCherokee",
                include_bytes!("../../assets/fonts/NotoSansCherokee-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansDevanagari",
                include_bytes!("../../assets/fonts/NotoSansDevanagari-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansEthiopic",
                include_bytes!("../../assets/fonts/NotoSansEthiopic-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansGeorgian",
                include_bytes!("../../assets/fonts/NotoSansGeorgian-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansGujarati",
                include_bytes!("../../assets/fonts/NotoSansGujarati-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansGurmukhi",
                include_bytes!("../../assets/fonts/NotoSansGurmukhi-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansHebrew",
                include_bytes!("../../assets/fonts/NotoSansHebrew-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansJavanese",
                include_bytes!("../../assets/fonts/NotoSansJavanese-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansKannada",
                include_bytes!("../../assets/fonts/NotoSansKannada-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansKhmer",
                include_bytes!("../../assets/fonts/NotoSansKhmer-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansLao",
                include_bytes!("../../assets/fonts/NotoSansLao-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansLepcha",
                include_bytes!("../../assets/fonts/NotoSansLepcha-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansLimbu",
                include_bytes!("../../assets/fonts/NotoSansLimbu-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansLisu",
                include_bytes!("../../assets/fonts/NotoSansLisu-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansMalayalam",
                include_bytes!("../../assets/fonts/NotoSansMalayalam-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansMeeteiMayek",
                include_bytes!("../../assets/fonts/NotoSansMeeteiMayek-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansMiao",
                include_bytes!("../../assets/fonts/NotoSansMiao-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansMyanmar",
                include_bytes!("../../assets/fonts/NotoSansMyanmar-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansNewTaiLue",
                include_bytes!("../../assets/fonts/NotoSansNewTaiLue-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansNushu",
                include_bytes!("../../assets/fonts/NotoSansNushu-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansOlChiki",
                include_bytes!("../../assets/fonts/NotoSansOlChiki-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansOriya",
                include_bytes!("../../assets/fonts/NotoSansOriya-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansPhagsPa",
                include_bytes!("../../assets/fonts/NotoSansPhagsPa-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansSinhala",
                include_bytes!("../../assets/fonts/NotoSansSinhala-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansSoraSompeng",
                include_bytes!("../../assets/fonts/NotoSansSoraSompeng-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansSymbols2",
                include_bytes!("../../assets/fonts/NotoSansSymbols2-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansSyriac",
                include_bytes!("../../assets/fonts/NotoSansSyriac-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansTaiLe",
                include_bytes!("../../assets/fonts/NotoSansTaiLe-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansTaiTham",
                include_bytes!("../../assets/fonts/NotoSansTaiTham-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansTaiViet",
                include_bytes!("../../assets/fonts/NotoSansTaiViet-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansTamil",
                include_bytes!("../../assets/fonts/NotoSansTamil-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansTangsa",
                include_bytes!("../../assets/fonts/NotoSansTangsa-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansTelugu",
                include_bytes!("../../assets/fonts/NotoSansTelugu-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansThaana",
                include_bytes!("../../assets/fonts/NotoSansThaana-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansTifinagh",
                include_bytes!("../../assets/fonts/NotoSansTifinagh-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansVai",
                include_bytes!("../../assets/fonts/NotoSansVai-Regular.ttf").as_slice(),
            ),
            (
                "NotoSansWancho",
                include_bytes!("../../assets/fonts/NotoSansWancho-Regular.ttf").as_slice(),
            ),
        ];
        for (name, raw) in scripts {
            let mut data = FontData::from_static(raw);
            if name == "NotoSerifTibetan" {
                data.tweak.scale = 0.96;
            }
            if name == "NotoNaskhArabic" {
                data.tweak.scale = 1.22;
            }
            definitions
                .font_data
                .insert(name.to_owned(), Arc::new(data));
        }
        let fallback = definitions
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        // Multiple faces in one TTC share a single mapping. Different weights that resolve
        // to exactly the same face also share a single FontData and glyph cache identity.
        let mut registered = BTreeMap::new();
        let mut register = |name: &str| -> Option<String> {
            let (file, index) = self.faces.get(name)?;
            let identity = (file.as_path(), *index);
            if let Some(existing) = registered.get(&identity).cloned() {
                return Some(existing);
            }
            let mut data = FontData::from_static(self.files.get(file)?.bytes());
            data.index = *index;
            if name == "tibetan" {
                data.tweak.scale = 1.35;
            }
            let key = name.to_owned();
            definitions.font_data.insert(key.clone(), Arc::new(data));
            registered.insert(identity, key.clone());
            Some(key)
        };
        if let Some(symbol) = register("windows-ui-symbols") {
            definitions
                .families
                .insert(FontFamily::Name("windows-ui-symbols".into()), vec![symbol]);
        }
        for (i, family) in [
            FontFamily::Proportional,
            FontFamily::Name("semibold".into()),
            FontFamily::Name("bold".into()),
        ]
        .into_iter()
        .enumerate()
        {
            let candidates = [
                format!("latin{i}"),
                format!("cjk{i}"),
                format!("korean{i}"),
                "tibetan".into(),
                "supplementary-han".into(),
                "symbols".into(),
                "scripts".into(),
                "south-east".into(),
            ];
            let mut order: Vec<String> = candidates
                .iter()
                .filter_map(|label| register(label))
                .chain(fallback.iter().cloned())
                .collect();
            let han = ["jino-han-regular", "jino-han", "jino-han-bold"][i];
            let mut extra = scripts.iter().map(|(name, _)| name.to_string());
            order.splice(0..0, extra.by_ref().take(7));
            order.extend(extra);
            order.insert(0, "jino-yi".to_string());
            order.insert(0, han.to_string());
            definitions
                .families
                .insert(FontFamily::Name(han.into()), order.clone());
            if i > 0 {
                let digits = if i == 2 {
                    "jino-digits-bold"
                } else {
                    "jino-digits"
                };
                let mut numeric = order.clone();
                numeric.insert(0, digits.to_string());
                definitions
                    .families
                    .insert(FontFamily::Name(digits.into()), numeric);
            }
            definitions.families.insert(family, order);
        }
        definitions
    }
}
pub(super) fn shared_fonts() -> &'static FontDefinitions {
    static SOURCES: OnceLock<Catalog> = OnceLock::new();
    static DEFINITIONS: OnceLock<FontDefinitions> = OnceLock::new();
    DEFINITIONS.get_or_init(|| SOURCES.get_or_init(Catalog::discover).install())
}

#[test]
fn island_122_fonts_without_system_catalog() {
    let defs = Box::leak(Box::new(Catalog::default())).install();
    let ctx = eframe::egui::Context::default();
    ctx.set_fonts(defs);
    let _ = ctx.run(Default::default(), |ctx| {
        let family = eframe::egui::FontId::new(14., FontFamily::Proportional);
        ctx.fonts(|f| {
            for ch in ('가'..='힣').chain('ꀀ'..='ꒌ').chain("สวัสดีค่ะใกล้รุ่ง 안녕하세요 日本語あいうヴァ བཀྲ་ཤིས་བདེ་ལེགས། ꓡꓲꓢꓴ ᠮᠣᠩᠭᠣᠯ မြန်မာ ສະບາຍດີ नमस्ते ਪੰਜਾਬੀ தமிழ் తెలుగు ಕನ್ನಡ हिन्दी বাংলা සිංහල ភាសាខ្មែរ עברית 你好 ქართული မြန်မာ Ελληνικά Україна 𖼀 ᥖᥭ ၶ Việt".chars())
                .chain(crate::rtl_text::display("بەبە بۆبۆ بڭب بھب بېب بىب").chars()).filter(|v|!v.is_whitespace()) {
                assert!(f.has_glyph(&family, ch), "{ch:?}");
            }
        });
        for (key, chars) in [
            ("jino-han", "小岛简洁天气ꀀꆈꌠꒌ"),
            ("jino-digits", "2026ꆈꌠ"),
            ("jino-han-regular", "ꆈꌠꁱꂷ"),
            ("jino-han-bold", "专注ꆈꌠ"),
            ("jino-han-regular", "皮肤市场"),
            ("jino-digits", "0123456789%"),
            ("jino-digits-bold", "09:41"),
        ] {
            let id = eframe::egui::FontId::new(14., FontFamily::Name(key.into()));
            for ch in chars.chars() {
                assert!(ctx.fonts(|f| f.has_glyph(&id, ch)));
            }
        }
    });
    let job = crate::paint::status_text("下载 35%", 12., eframe::egui::Color32::WHITE);
    assert_eq!(
        job.sections[0].format.font_id.family,
        FontFamily::Name("jino-han".into())
    );
    assert_eq!(
        job.sections[1].format.font_id.family,
        FontFamily::Name("jino-digits".into())
    );
}
