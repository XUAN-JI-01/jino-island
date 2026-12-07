use crate::{stage::Canvas, Target};
use image::{codecs::png::PngEncoder, ExtendedColorType, ImageEncoder};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};

pub(crate) fn png(path: &Path, canvas: Canvas, rgba: &[u8]) -> io::Result<()> {
    let [width, height] = canvas.pixels;
    let mut bytes = Vec::new();
    PngEncoder::new(&mut bytes)
        .write_image(rgba, width, height, ExtendedColorType::Rgba8)
        .map_err(io::Error::other)?;
    daozai::model::atomic_write(path, &bytes)
}

pub(crate) struct Encoder {
    child: Option<Child>,
    draft: PathBuf,
    dest: PathBuf,
}
impl Encoder {
    fn start(dest: PathBuf, canvas: Canvas) -> io::Result<Self> {
        let parent = dest.parent().unwrap_or(Path::new("."));
        let mut index = 0u64;
        let draft = loop {
            let candidate = parent.join(format!(".dabai-{}-{index}.mp4", std::process::id()));
            match fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&candidate)
            {
                Ok(_) => break candidate,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => index += 1,
                Err(e) => return Err(e),
            }
        };
        let mut result = Self {
            child: None,
            draft,
            dest,
        };
        let [w, h] = canvas.pixels;
        let mut cmd = Command::new("ffmpeg");
        cmd.args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-y",
            "-f",
            "rawvideo",
            "-pixel_format",
            "rgba",
            "-video_size",
        ])
        .arg(format!("{w}x{h}"))
        .args([
            "-framerate",
            "60",
            "-i",
            "pipe:0",
            "-an",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "15",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
            "-f",
            "mp4",
        ])
        .arg(&result.draft)
        .stdin(Stdio::piped())
        .stdout(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        result.child = Some(
            cmd.spawn()
                .map_err(|e| io::Error::new(e.kind(), format!("无法启动 ffmpeg：{e}")))?,
        );
        Ok(result)
    }
    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.child
            .as_mut()
            .and_then(|c| c.stdin.as_mut())
            .ok_or_else(|| io::Error::other("编码管道已关闭"))?
            .write_all(bytes)
    }
    fn finish(mut self) -> io::Result<()> {
        let child = self
            .child
            .as_mut()
            .ok_or_else(|| io::Error::other("编码器未启动"))?;
        drop(child.stdin.take());
        let status = child.wait()?;
        self.child.take();
        if !status.success() {
            return Err(io::Error::other(format!("ffmpeg 返回 {status}")));
        }
        fs::rename(&self.draft, &self.dest)
    }
}
impl Drop for Encoder {
    fn drop(&mut self) {
        if let Some(child) = self.child.as_mut() {
            drop(child.stdin.take());
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = fs::remove_file(&self.draft);
    }
}

pub(crate) enum Movie {
    H264(Encoder),
    Raw(io::BufWriter<io::Stdout>),
    Dry,
}
impl Movie {
    pub fn start(target: Target, canvas: Canvas) -> io::Result<Self> {
        if std::env::var_os("DAOZAI_FAST").is_some() {
            return Ok(Self::Dry);
        }
        match target {
            Target::Movie(dest) => Encoder::start(dest, canvas).map(Self::H264),
            Target::Stdout => Ok(Self::Raw(io::BufWriter::new(io::stdout()))),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "需要一个视频输出目标",
            )),
        }
    }
    pub fn write(&mut self, rgba: &[u8]) -> io::Result<()> {
        match self {
            Self::H264(e) => e.send(rgba),
            Self::Raw(out) => out.write_all(rgba),
            Self::Dry => Ok(()),
        }
    }
    pub fn finish(self) -> io::Result<()> {
        match self {
            Self::H264(e) => e.finish(),
            Self::Raw(mut out) => out.flush(),
            Self::Dry => Ok(()),
        }
    }
}

pub(crate) struct Dumps {
    dir: PathBuf,
    step: u32,
}
impl Dumps {
    pub fn from_env() -> io::Result<Option<Self>> {
        let Some(dir) = std::env::var_os("DAOZAI_DUMP").map(PathBuf::from) else {
            return Ok(None);
        };
        let Some(raw) = std::env::var_os("DAOZAI_DUMP_EVERY") else {
            return Ok(None);
        };
        let step = raw.to_str().and_then(|v| v.parse().ok()).unwrap_or(30);
        if step == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "DAOZAI_DUMP_EVERY 必须大于 0",
            ));
        }
        fs::create_dir_all(&dir)?;
        Ok(Some(Self { dir, step }))
    }
    pub fn write(&self, frame: u32, rgba: &[u8]) -> io::Result<()> {
        if frame % self.step == 0 {
            fs::write(self.dir.join(format!("f_{frame:05}.rgba")), rgba)
        } else {
            Ok(())
        }
    }
}
