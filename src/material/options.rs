#[derive(Clone)]
pub struct Options {
    pub controls: bool,
    pub glass_foreground: bool,
    pub shadow: Option<f32>,
    pub stiffness: f32,
    pub damping: f32,
    pub params: [f32; 32],
}
impl Options {
    const STANDARD: Self = Self {
        controls: true,
        glass_foreground: false,
        shadow: None,
        stiffness: 1.,
        damping: 0.5,
        params: [0.; 32],
    };
}
impl Default for Options {
    fn default() -> Self {
        Self::STANDARD
    }
}
#[derive(Default, Debug, Copy, Clone)]
pub struct Appearance {
    pub ready: bool,
    pub light: bool,
    pub glass_foreground: bool,
    pub controls: bool,
    pub shadow: Option<f32>,
}
pub(crate) const LIQUID_SHADER: &str = include_str!("capsule.wgsl");
pub struct Builtin {
    pub id: &'static str,
    pub options: Options,
    pub source: &'static str,
}
impl Builtin {
    pub fn liquid() -> Self {
        Self {
            id: "dabai.capsule-optics",
            options: Options {
                glass_foreground: true,
                shadow: Some(1.),
                ..Options::STANDARD
            },
            source: LIQUID_SHADER,
        }
    }
}
