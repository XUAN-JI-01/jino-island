#[cfg(windows)]
#[path = "codex_bridge/mod.rs"]
mod adapter;

#[cfg(windows)]
fn main() {
    let code = adapter::run().unwrap_or_else(|message| {
        eprintln!("{message}");
        1
    });
    std::process::exit(code);
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Jino的小岛 Codex 启动适配器仅支持 Windows");
    std::process::exit(1);
}
