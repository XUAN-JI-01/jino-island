//! Display choices keep persistent keys separate from presentation and historical migrations.

macro_rules! choice {
    ($name:ident { $default:ident = $first:literal, $( $item:ident = $key:literal ),+ $(,)? }) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub enum $name {
            #[default]
            $default,
            $( $item ),+
        }

        impl $name {
            pub fn key(self) -> &'static str {
                match self { Self::$default => $first, $( Self::$item => $key ),+ }
            }
            fn decode(key: &str) -> Option<Self> {
                match key {
                    $first => Some(Self::$default),
                    $( $key => Some(Self::$item), )+
                    _ => None,
                }
            }
        }
    };
}

choice!(Skin {
    Classic = "classic",
    Liquid = "liquid",
    Cream = "cream",
    GlassLight = "glass_light",
    GlassDark = "frosted",
    Fluid = "fluid",
});
choice!(IslandShape { Pill = "pill", Notch = "notch" });
choice!(Dock { Top = "top", Bottom = "bottom", Left = "left", Right = "right" });
choice!(ResidentDate { Off = "off", Gregorian = "gregorian", LunarOnly = "lunar-only", Lunar = "lunar" });

/// Names and descriptions are resolved in the active UI language at paint time.
struct ChoiceText {
    title: (&'static str, &'static str),
    detail: (&'static str, &'static str),
}
impl ChoiceText {
    fn label(&self) -> &'static str {
        crate::locale::wording(self.title.0, self.title.1)
    }
    fn description(&self) -> &'static str {
        crate::locale::wording(self.detail.0, self.detail.1)
    }
}

impl Skin {
    pub const ALL: [Self; 3] = [Self::Classic, Self::GlassDark, Self::Liquid];
    pub fn parse(key: &str) -> Self {
        if matches!(key, "glass" | "glass_dark") {
            return Self::GlassDark;
        }
        match Self::decode(key) {
            Some(Self::GlassLight | Self::Fluid) => Self::GlassDark,
            Some(Self::Cream) | None => Self::Classic,
            Some(choice) => choice,
        }
    }
    fn text(self) -> ChoiceText {
        match self {
            Self::Classic => ChoiceText {
                title: ("经典", "Classic"),
                detail: ("低开销 · 纯色胶囊。", "Low · Solid capsule."),
            },
            Self::GlassDark => ChoiceText {
                title: ("磨砂玻璃", "Frosted Glass"),
                detail: ("中等开销 · 背景由 Windows 模糊，明暗随主题切换。", "Medium · Windows blur follows your light or dark theme."),
            },
            Self::Liquid => ChoiceText {
                title: ("液态玻璃", "Liquid Glass"),
                detail: ("高开销 · 实时折射身后的桌面，边缘随展开动作弯曲。", "High · Refracts the desktop as the capsule expands."),
            },
            Self::Cream => ChoiceText {
                title: ("奶油", "Cream"),
                detail: ("暖白底色配深棕文字和橙色强调，柔和明亮。", "Warm white with dark brown text and orange accents."),
            },
            Self::GlassLight => ChoiceText {
                title: ("毛玻璃·浅", "Frosted Light"),
                detail: ("浅色磨砂玻璃，透出身后桌面的颜色，文字为深色；按背景明暗自动调整，保证清晰。", "Light frosted glass with dark text that adapts to the background."),
            },
            Self::Fluid => ChoiceText {
                title: ("悬浮云", "Floating Cloud"),
                detail: ("半透明灰底随音乐封面换色，光晕跟随鼠标，播放进度带有渐隐光尾。皮肤作者：啵（@hanhb123）。", "A translucent skin tinted by album art, with a cursor glow and a fading progress trail. By @hanhb123."),
            },
        }
    }
    pub fn label(self) -> &'static str {
        self.text().label()
    }
    pub fn description(self) -> &'static str {
        self.text().description()
    }
    pub fn is_glass(self) -> bool {
        matches!(self, Self::GlassDark | Self::GlassLight)
    }
}

impl IslandShape {
    pub const ALL: [Self; 2] = [Self::Pill, Self::Notch];
    pub fn parse(key: &str) -> Self {
        Self::decode(key).unwrap_or_default()
    }
    fn text(self) -> ChoiceText {
        match self {
            Self::Pill => ChoiceText {
                title: ("胶囊", "Pill"),
                detail: (
                    "悬浮在屏幕顶边下方，四角圆润，收起时是完整的胶囊。",
                    "A rounded pill that floats just inside the screen edge.",
                ),
            },
            Self::Notch => ChoiceText {
                title: ("刘海", "Notch"),
                detail: (
                    "贴着屏幕顶边，顶部两侧向外柔和过渡，像屏幕刘海。",
                    "A notch with curved shoulders that sit flush with the screen edge.",
                ),
            },
        }
    }
    pub fn label(self) -> &'static str {
        self.text().label()
    }
    pub fn description(self) -> &'static str {
        self.text().description()
    }
}

impl Dock {
    pub const ALL: [Self; 4] = [Self::Top, Self::Bottom, Self::Left, Self::Right];
    pub fn parse(key: &str) -> Self {
        Self::decode(key).unwrap_or_default()
    }
    pub fn label(self) -> &'static str {
        let (zh, en) = match self {
            Self::Bottom => ("底部", "Bottom"),
            Self::Left => ("左侧", "Left"),
            Self::Right => ("右侧", "Right"),
            Self::Top => ("顶部", "Top"),
        };
        crate::locale::wording(zh, en)
    }
    pub fn is_side(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
}

impl ResidentDate {
    pub(super) fn parse(key: &str) -> Self {
        Self::decode(key).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoder_accepts_all_historical_skin_keys_and_keeps_the_menu_order() {
        let keys = [
            "",
            "classic",
            "cream",
            "glass",
            "glass_dark",
            "glass_light",
            "fluid",
            "frosted",
            "liquid",
        ];
        let expected = [
            Skin::Classic,
            Skin::Classic,
            Skin::Classic,
            Skin::GlassDark,
            Skin::GlassDark,
            Skin::GlassDark,
            Skin::GlassDark,
            Skin::GlassDark,
            Skin::Liquid,
        ];
        assert_eq!(keys.map(Skin::parse), expected);
        assert_eq!(Skin::ALL.map(Skin::key), ["classic", "frosted", "liquid"]);
        assert_eq!(Dock::ALL.map(|dock| Dock::parse(dock.key())), Dock::ALL);
        assert_eq!(
            IslandShape::ALL.map(|shape| IslandShape::parse(shape.key())),
            IslandShape::ALL
        );
        assert_eq!(Dock::parse("missing"), Dock::Top);
        assert_eq!(IslandShape::parse("missing"), IslandShape::Pill);
        for mode in [
            ResidentDate::Off,
            ResidentDate::Lunar,
            ResidentDate::LunarOnly,
            ResidentDate::Gregorian,
        ] {
            assert_eq!(ResidentDate::parse(mode.key()), mode);
        }
        assert_eq!(ResidentDate::parse("missing"), ResidentDate::Off);
    }
}
