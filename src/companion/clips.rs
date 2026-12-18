//! 原作 GIF 的 GCE 延迟由 Rust 从内嵌素材逐帧读取。画笔仅按索引取像素，不再运行第二个动画时钟。
use serde::Serialize;
use std::sync::OnceLock;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
#[repr(usize)]
pub enum Clip {
    Idle,
    Appear,
    Drag,
    Fall,
    Exit,
}
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Frame {
    pub name: Clip,
    pub index: usize,
    pub baseline: f64,
}
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Action {
    pub name: Clip,
    pub elapsed: f64,
}
pub const CLIPS: [Clip; 5] = [Clip::Idle, Clip::Appear, Clip::Drag, Clip::Fall, Clip::Exit];
impl Clip {
    pub fn bytes(self) -> &'static [u8] {
        match self {
            Self::Idle => include_bytes!("../../assets/dodo/idle.gif"),
            Self::Appear => include_bytes!("../../assets/dodo/appear.gif"),
            Self::Drag => include_bytes!("../../assets/dodo/drag.gif"),
            Self::Fall => include_bytes!("../../assets/dodo/fall.gif"),
            Self::Exit => include_bytes!("../../assets/dodo/exit.gif"),
        }
    }
    pub fn times(self) -> &'static [f64] {
        static TIMES: OnceLock<[Vec<f64>; 5]> = OnceLock::new();
        &TIMES.get_or_init(|| CLIPS.map(|c| delays(c.bytes()).expect("内置 GIF 无效")))
            [self as usize]
    }
    pub fn duration(self) -> f64 {
        *self.times().last().unwrap()
    }
    pub fn frame(self, elapsed: f64) -> Frame {
        let times = self.times();
        let i = times
            .partition_point(|t| *t <= elapsed)
            .min(times.len() - 1);
        let extra = if self == Self::Appear {
            16. * ((28. - i as f64) / 3.).clamp(0., 1.)
        } else {
            0.
        };
        Frame {
            name: self,
            index: i,
            baseline: if self == Self::Drag {
                192.
            } else {
                186. + extra
            },
        }
    }
}
fn delays(data: &[u8]) -> Option<Vec<f64>> {
    fn palette(flag: u8) -> usize {
        if flag & 128 != 0 {
            3 * (2 << (flag & 7))
        } else {
            0
        }
    }
    fn sub_blocks(data: &[u8], mut idx: usize) -> Option<usize> {
        loop {
            let n = *data.get(idx)? as usize;
            idx += 1;
            if n == 0 {
                return Some(idx);
            }
            idx += n;
        }
    }
    if !data.starts_with(b"GIF8") {
        return None;
    }
    let mut idx = 13 + palette(*data.get(10)?);
    let mut out = vec![];
    let mut elapsed = 0.;
    let mut delay = None;
    loop {
        match *data.get(idx)? {
            0x21 => {
                if *data.get(idx + 1)? == 0xf9 && *data.get(idx + 2)? == 4 {
                    delay = Some(
                        u16::from_le_bytes([*data.get(idx + 4)?, *data.get(idx + 5)?]) as f64
                            / 100.,
                    );
                }
                idx = sub_blocks(data, idx + 2)?;
            }
            0x2c => {
                let colors = palette(*data.get(idx + 9)?);
                elapsed += delay.take()?;
                out.push(elapsed);
                idx = sub_blocks(data, idx + 11 + colors)?;
            }
            0x3b => return (!out.is_empty()).then_some(out),
            _ => return None,
        }
    }
}
