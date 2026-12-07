//! Offscreen only. Pass a movie filename, "-" for raw RGBA, or "--gallery [directory]".
mod fixtures;
mod output;
mod playback;
mod raster;
mod scene;
mod stage;

use std::{ffi::OsString, io, path::PathBuf, process::ExitCode};

#[derive(Debug, PartialEq)]
enum Target {
    Movie(PathBuf),
    Stdout,
    Gallery(PathBuf),
    Help,
}

fn arguments(values: impl IntoIterator<Item = OsString>) -> io::Result<Target> {
    let mut args = values.into_iter();
    let target = match args.next() {
        None => Target::Movie("daozai-demo.mp4".into()),
        Some(flag) if flag == "--gallery" => Target::Gallery(
            args.next()
                .map(PathBuf::from)
                .unwrap_or_else(|| "preview".into()),
        ),
        Some(flag) if flag == "--help" || flag == "-h" => Target::Help,
        Some(flag) if flag == "-" => Target::Stdout,
        Some(name) => Target::Movie(name.into()),
    };
    if args.next().is_some() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "请提供一个输出路径，或使用 --gallery <目录>",
        ));
    }
    Ok(target)
}

fn run() -> io::Result<()> {
    let target = arguments(std::env::args_os().skip(1))?;
    if target == Target::Help {
        println!("daozai-record [输出.mp4 | - | --gallery [目录]]");
        return Ok(());
    }
    let fixture = fixtures::Profile::create()?;
    match target {
        Target::Gallery(dir) => scene::gallery(&dir),
        Target::Movie(_) | Target::Stdout => playback::render(target, &fixture),
        Target::Help => Ok(()),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("导出失败：{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gallery_stdout_and_unicode_paths_are_distinct() {
        let parse = |args: &[&str]| arguments(args.iter().map(OsString::from));
        assert_eq!(parse(&[]).unwrap(), Target::Movie("daozai-demo.mp4".into()));
        assert_eq!(parse(&["-"]).unwrap(), Target::Stdout);
        assert_eq!(
            parse(&["--gallery"]).unwrap(),
            Target::Gallery("preview".into())
        );
        assert_eq!(
            parse(&["--gallery", "截图 2026"]).unwrap(),
            Target::Gallery("截图 2026".into())
        );
        assert!(parse(&["demo.mp4", "other.mp4"]).is_err());
    }
}
