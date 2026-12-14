//! Stable preference identifiers and their presentation labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Profile,
    Web,
    Plan,
    Relay,
    Wallet,
}

macro_rules! sources {
    ($($variant:ident => ($stored:literal,$english:literal,$kind:ident)),+ $(,)?) => {
        #[derive(Clone,Copy,Debug,PartialEq,Eq,Hash)]
        pub enum Provider { $($variant),+ }
        impl Provider {
            pub const ALL:[Self;20]=[$(Self::$variant),+];
            pub fn name(self)->&'static str {match self {$(Self::$variant=>$stored),+}}
            pub(crate) fn display_name(self)->&'static str {
                if crate::locale::is_english(){match self {$(Self::$variant=>$english),+}}else{self.name()}
            }
            fn kind(self)->Kind {match self {$(Self::$variant=>Kind::$kind),+}}
        }
    };
}
sources! {
    Codex => ("Codex","Codex",Profile),
    Claude => ("Claude","Claude",Profile),
    Kimi => ("Kimi","Kimi",Profile),
    GrokBot => ("Grok Bot","Grok Bot",Web),
    Gemini => ("Gemini","Gemini",Web),
    ZCode => ("ZCode","ZCode",Web),
    WorkBuddy => ("WorkBuddy","WorkBuddy",Wallet),
    DeepSeek => ("DeepSeek","DeepSeek",Wallet),
    OpenCodeGo => ("OpenCode Go","OpenCode Go",Plan),
    MiniMax => ("MiniMax","MiniMax",Plan),
    Glm => ("GLM","GLM",Plan),
    NewApi => ("New API","New API",Relay),
    OneApi => ("One API","One API",Relay),
    Sub2Api => ("Sub2API","Sub2API",Relay),
    Kiro => ("Kiro","Kiro",Web),
    Doubao => ("豆包","Doubao",Web),
    RelayGeneral => ("通用余额","General balance",Relay),
    RelayCustom => ("自定义查询","Custom query",Relay),
    Antigravity => ("Antigravity","Antigravity",Profile),
    Jimeng => ("即梦","Jimeng",Wallet),
}
impl Default for Provider {
    fn default() -> Self {
        Self::Codex
    }
}
impl Provider {
    pub fn api_key(self) -> bool {
        matches!(self.kind(), Kind::Plan | Kind::Relay)
    }
    pub fn relay(self) -> bool {
        self.kind() == Kind::Relay
    }
    pub fn balance(self) -> bool {
        matches!(self.kind(), Kind::Wallet | Kind::Relay)
    }
    pub(super) fn parse(name: &str) -> Option<Self> {
        let name = name.trim();
        if name.eq_ignore_ascii_case("grokbot") {
            return Some(Self::GrokBot);
        }
        if name.eq_ignore_ascii_case("doubao") {
            return Some(Self::Doubao);
        }
        Self::ALL
            .into_iter()
            .find(|p| name.eq_ignore_ascii_case(p.name()))
    }
}

// The wire id is independent of the visible language. Missing preferences use the first entry.
macro_rules! options {
    ($name:ident,$count:literal; $($variant:ident,$key:literal,$zh:literal,$en:literal);+ $(;)?) => {
        #[derive(Clone,Copy,Debug,PartialEq,Eq)]
        pub enum $name { $($variant),+ }
        impl Default for $name {fn default()->Self{Self::ALL[0]}}
        impl $name {
            pub const ALL:[Self;$count]=[$(Self::$variant),+];
            pub fn key(self)->&'static str{match self {$(Self::$variant=>$key),+}}
            pub fn label(self)->&'static str{match self {$(Self::$variant=>crate::tr!($zh,$en)),+}}
            pub(super) fn lookup(key:&str)->Option<Self>{Self::ALL.into_iter().find(|item|item.key()==key)}
        }
    };
}
options!(Accent,8;
    Brand,"brand","跟随厂商","Service color";
    Violet,"violet","蓝紫","Violet";
    Orange,"orange","暖橙","Orange";
    Blue,"blue","湛蓝","Blue";
    Cyan,"cyan","青蓝","Cyan";
    Pink,"pink","玫红","Pink";
    Gold,"gold","金黄","Gold";
    Green,"green","翠绿","Green");
options!(RelayIcon,7;
    Key,"key","默认钥匙","Default key";
    Layers,"layers","叠层","Layers";
    Plane,"plane","纸飞机","Paper plane";
    Bolt,"bolt","闪电","Lightning";
    Link,"link","连接","Link";
    Arrows,"arrows","双向箭头","Two arrows";
    Box,"box","方盒","Box");
