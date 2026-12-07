use std::{fmt, time::Duration};

#[derive(Clone, Copy)]
pub(super) enum Phase {
    Input,
    Crop,
    Readback,
    Bridge,
    Flush,
    Hit,
    Frost,
    Region,
    Style,
}

#[derive(Default)]
pub struct WindowUpdateTimings([Duration; 9]);
impl WindowUpdateTimings {
    pub(super) fn record(&mut self, phase: Phase, cost: Duration) {
        self.0[phase as usize] = cost;
    }
    #[cfg(test)]
    pub(super) fn elapsed(&self, phase: Phase) -> Duration {
        self.0[phase as usize]
    }
}
impl fmt::Display for WindowUpdateTimings {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        const TEXT: [(&str, Phase); 9] = [
            ("输入 ", Phase::Input),
            ("、裁剪 ", Phase::Crop),
            ("（GL 读回 ", Phase::Readback),
            ("、过渡层 ", Phase::Bridge),
            ("、DwmFlush ", Phase::Flush),
            ("）、命中区 ", Phase::Hit),
            ("、模糊底板 ", Phase::Frost),
            ("、轮廓 ", Phase::Region),
            ("、样式 ", Phase::Style),
        ];
        for (prefix, phase) in TEXT {
            write!(
                out,
                "{prefix}{:.1}",
                self.0[phase as usize].as_secs_f64() * 1000.
            )?;
        }
        Ok(())
    }
}
