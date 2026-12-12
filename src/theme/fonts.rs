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
        if let Some(user)=std::env::var_os("LOCALAPPDATA") {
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
        add("jino-han".into(), &[("SourceHanSansCN-Medium.otf",0),("SourceHanSansCN-Regular.otf",0)]);
        add("jino-digits".into(), &[("HarmonyOS_Sans_SC_Medium.ttf",0),("HarmonyOS_Sans_SC_Regular.ttf",0)]);
        for i in 0..3 {
            add(format!("latin{i}"), LATIN[i]);
            add(format!("cjk{i}"), HAN[i]);
            add(format!("korean{i}"), HANGUL[usize::from(i != 0)]);
        }
        catalog
    }
    fn install(&'static self) -> FontDefinitions {
        let mut definitions = FontDefinitions::default();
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
            ];
            let order: Vec<String> = candidates
                .iter()
                .filter_map(|label| register(label))
                .chain(fallback.iter().cloned())
                .collect();
            if i==1 {
                for key in ["jino-han","jino-digits"] {
                    let mut list: Vec<String> = register(key).into_iter().collect();
                    list.extend_from_slice(&order);
                    definitions.families.insert(FontFamily::Name(key.into()), list);
                }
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
