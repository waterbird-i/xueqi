//! 仅在主线程借用显示列表。原生编码器返回前复制全部顶点，回执仍经事件队列验收。
use super::{Event, post};
use crate::{
    companion::{events::Ink, motion::Pose},
    draw::Frame,
    geometry::Rect,
    surface::Receipt,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use std::{collections::HashMap, sync::OnceLock};

#[repr(C)]
#[derive(Default, Copy, Clone)]
struct Slice {
    data: *const u8,
    len: usize,
}
impl Slice {
    fn from<T>(v: &[T]) -> Self {
        Self {
            data: v.as_ptr().cast(),
            len: std::mem::size_of_val(v),
        }
    }
}
const POSE_LEN: usize = 38;
#[repr(C)]
struct Draw {
    epoch: u64,
    seq: u64,
    w: f64,
    h: f64,
    dpr: f64,
    time: f64,
    clip: [f64; 4],
    dock: [f64; 4],
    radius: f64,
    frost: [f64; 4],
    occlusion: Slice,
    piles: Slice,
    ranges: Slice,
    sprites: [Slice; 4],
    pose: [f64; POSE_LEN],
    original: Slice,
    contact_sheet: Slice,
    contact: usize,
    contact_appear: bool,
    delay: u32,
    draw_delay: u32,
    battery: bool,
    capture: bool,
}
#[repr(C)]
struct ResultFrame {
    epoch: u64,
    seq: u64,
    ink: [f64; 4],
    submitted: f64,
    wall: f64,
    draw: f64,
    draws: usize,
    width: u32,
    height: u32,
}
unsafe extern "C" {
    fn xq_metal_open(web: u64, screen: u64, bounds: Rect, shader: Slice, atlas: Slice) -> bool;
    fn xq_metal_active(web: u64) -> bool;
    fn xq_metal_draw(web: u64, frame: &Draw);
    fn xq_metal_fail();
}
pub fn open(web: u64, screen: u64, bounds: Rect) -> bool {
    if std::env::var("XQ_RENDERER").as_deref() == Ok("webkit") {
        return false;
    }
    unsafe {
        xq_metal_open(
            web,
            screen,
            bounds,
            Slice::from(include_bytes!("../../native/snow.metal")),
            Slice::from(include_bytes!("../../assets/metal-atlas.png")),
        )
    }
}
pub fn active(web: u64) -> bool {
    unsafe { xq_metal_active(web) }
}
pub fn fail() {
    unsafe { xq_metal_fail() }
}
#[derive(Deserialize)]
struct Region {
    u0: f32,
    v0: f32,
    u1: f32,
    v1: f32,
}
type Sprite = [f32; 16];
fn regions() -> &'static HashMap<String, Region> {
    static REGIONS: OnceLock<HashMap<String, Region>> = OnceLock::new();
    REGIONS.get_or_init(|| {
        serde_json::from_str(include_str!("../../assets/metal-regions.json"))
            .expect("内置图集坐标无效")
    })
}
fn sprite(rect: [f32; 6], r: &Region, rgb: [f32; 3], a: f32, lane: Option<[f64; 2]>) -> Sprite {
    let [x, y, w, h, rot, z] = rect;
    let [lo, hi] = lane.unwrap_or([-1e6, 1e6]);
    [
        x,
        y,
        w,
        h,
        rot,
        z,
        r.u0,
        r.v0,
        r.u1,
        r.v1,
        rgb[0] * a,
        rgb[1] * a,
        rgb[2] * a,
        a,
        lo as f32,
        hi as f32,
    ]
}
fn batches(frame: &Frame<'_>, points: &[u8]) -> [Vec<Sprite>; 4] {
    let map = regions();
    let tex = [
        "flake", "crystal0", "crystal1", "crystal2", "bokeh", "clump0", "clump1", "puff",
        "sparkle", "flake",
    ]
    .map(|n| &map[n]);
    let mut b: [Vec<Sprite>; 4] = Default::default();
    b[2].reserve(points.len() / 28);
    for p in points.chunks_exact(28) {
        let [id, x, y, size, angle, z, a] =
            std::array::from_fn(|i| f32::from_le_bytes(p[4 * i..4 * i + 4].try_into().unwrap()));
        let id = id as usize;
        let (batch, rgb) = match id {
            9 => (0, [1.; 3]),
            8 => (3, [0.85, 0.94, 1.]),
            7 => (2, [0.86, 0.88, 0.92]),
            _ => (2, [1.; 3]),
        };
        b[batch].push(sprite([x, y, size, size, angle, z], tex[id], rgb, a, None));
    }
    for s in &frame.actors.sprites {
        b[if s.add { 3 } else { 1 }].push(sprite(
            [s.x, s.y, s.w, s.h, s.angle, s.z].map(|x| x as f32),
            &map[s.name],
            s.rgb.map(|v| v as f32),
            s.alpha as f32,
            s.lane,
        ));
    }
    for (v, limit) in b.iter_mut().zip([4000, 4096, 9000, 1500]) {
        v.truncate(limit)
    }
    b
}
const SHEETS: [&[u8]; 5] = [
    include_bytes!("../../assets/frames/idle.png"),
    include_bytes!("../../assets/frames/appear.png"),
    include_bytes!("../../assets/frames/drag.png"),
    include_bytes!("../../assets/frames/fall.png"),
    include_bytes!("../../assets/frames/exit.png"),
];
fn pose(p: Option<Pose>) -> ([f64; POSE_LEN], Slice) {
    let mut data = [0.; POSE_LEN];
    let Some(p) = p else {
        return (data, Slice::default());
    };
    if let Some(f) = p.original {
        data[..4].copy_from_slice(&[2., f.name as usize as f64, f.index as f64, f.baseline]);
        return (data, Slice::from(SHEETS[f.name as usize]));
    }
    data[..18].copy_from_slice(&[
        1.,
        p.x,
        p.y,
        p.tilt,
        p.squish,
        p.look,
        p.down.unwrap_or_default(),
        p.down.is_some() as u8 as f64,
        p.tip_x,
        p.tip_y,
        p.blink as u8 as f64,
        p.clock.unwrap_or(-1.),
        p.hum as u8 as f64,
        p.dust,
        p.proud as u8 as f64,
        p.startle as u8 as f64,
        p.bang,
        p.stars,
    ]);
    for (slot, f) in data[18..32].chunks_exact_mut(7).zip(p.feet) {
        slot.copy_from_slice(&[f.side, f.x, f.y, f.width, f.angle, f.knee, f.toe_shift]);
    }
    data[32] = p.yaw.unwrap_or_default();
    data[33] = p.puff.unwrap_or(-1.);
    if let Some(f) = p.flake {
        data[34..].copy_from_slice(&[f.x, f.y, f.angle, f.size]);
    }
    (data, Slice::default())
}
pub fn draw(web: u64, f: &Frame<'_>, (piles, flakes): (&[u8], &[u8])) -> bool {
    if !active(web) {
        return false;
    }
    let mut occlusion = Vec::with_capacity(f.windows.len() * 6);
    for w in f.windows {
        let r = w.rect;
        let z = (0.02 + w.z.min(600) as f64 * 0.0015) as f32;
        for (x, y) in [
            (r.x, r.y),
            (r.right(), r.y),
            (r.x, r.bottom()),
            (r.right(), r.y),
            (r.right(), r.bottom()),
            (r.x, r.bottom()),
        ] {
            occlusion.push([x as f32, y as f32, z]);
        }
    }
    let batches = batches(f, flakes);
    let (pose, original) = pose(f.actors.pose);
    let packet = Draw {
        epoch: f.epoch,
        seq: f.seq,
        w: f.w,
        h: f.h,
        dpr: f.dpr,
        time: f.time,
        clip: [f.clip.x0, f.clip.y0, f.clip.x1, f.clip.y1],
        dock: f.dock.map_or([0.; 4], |d| [d.x0, d.y0, d.x1, d.y1]),
        radius: f.radius,
        frost: [
            f.frost.amount,
            f.frost.weather,
            f.frost.spread,
            f.frost.thaw,
        ],
        occlusion: Slice::from(&occlusion),
        piles: Slice::from(piles),
        ranges: Slice::from(&f.ranges),
        sprites: std::array::from_fn(|i| Slice::from(&batches[i])),
        pose,
        original,
        contact_sheet: f
            .contact
            .map(|(name, _)| Slice::from(SHEETS[name as usize]))
            .unwrap_or_default(),
        contact_appear: matches!(f.contact, Some((crate::companion::clips::Clip::Appear, _))),
        contact: f.contact.map_or(0, |(_, n)| n),
        delay: f.delay_ack.unwrap_or(0),
        draw_delay: f.draw_delay.unwrap_or(0),
        battery: f.frost_static,
        capture: f.capture,
    };
    unsafe { xq_metal_draw(web, &packet) };
    true
}
#[unsafe(no_mangle)]
extern "C" fn xq_metal_receipt(web: u64, r: &ResultFrame, png: Slice) {
    let [left, top, right, bottom] = r.ink;
    let capture = (png.len > 0).then(|| {
        let bytes = unsafe { std::slice::from_raw_parts(png.data, png.len) };
        format!("data:image/png;base64,{}", STANDARD.encode(bytes))
    });
    post(Event::Metal(
        web,
        Box::new(Receipt {
            epoch: r.epoch,
            seq: r.seq,
            ink: (right > left && bottom > top).then_some(Ink {
                left,
                top,
                right,
                bottom,
            }),
            submitted: r.submitted,
            submitted_wall_ms: r.wall,
            draw_ms: r.draw,
            draws: r.draws,
            width: r.width,
            height: r.height,
            capture,
            reply_bytes: 0,
            reply_parse_ms: 0.,
            reply_serialize_ms: 0.,
            parse_ms: 0.,
            decode_ms: 0.,
        }),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::{discard_page, next};

    #[test]
    fn atlas_and_sprite_layout_match_the_shader() {
        let png = include_bytes!("../../assets/metal-atlas.png");
        assert_eq!(&png[16..24], &[0, 0, 8, 0, 0, 0, 4, 0]);
        for r in regions().values() {
            assert!(0. <= r.u0 && r.u0 < r.u1 && r.u1 <= 1.);
            assert!(0. <= r.v0 && r.v0 < r.v1 && r.v1 <= 1.);
        }
        let r = &regions()["inkHead"];
        let v = sprite(
            [1., 2., 3., 4., 5., 6.],
            r,
            [1., 0.5, 0.],
            0.5,
            Some([10., 20.]),
        );
        assert_eq!(std::mem::size_of_val(&v), 64);
        assert_eq!(v[6..10], [r.u0, r.v0, r.u1, r.v1]);
        assert_eq!(v[10..], [0.5, 0.25, 0., 0.5, 10., 20.]);
        for name in crate::companion::clips::CLIPS {
            let png = SHEETS[name as usize];
            let dimension = |i| u32::from_be_bytes(png[i..i + 4].try_into().unwrap()) as usize;
            assert_eq!(dimension(16), 1200);
            assert_eq!(dimension(20), 1200);
            assert!(name.times().len() <= 36);
        }
    }

    #[test]
    fn native_ink_ignores_alpha_23_and_includes_24_at_the_edges() {
        unsafe extern "C" {
            fn xq_ink_bounds(rgba: *const u8, bounds: *mut f64);
        }
        let mut pixels = [[255_u8, 0, 0, 23]; 64 * 64];
        let mut b = [0.; 4];
        unsafe { xq_ink_bounds(pixels.as_ptr().cast(), b.as_mut_ptr()) };
        assert!(b[0] >= b[2] && b[1] >= b[3]);
        pixels[64 * 7 + 5][3] = 24;
        pixels[64 * 64 - 1][3] = 255;
        unsafe { xq_ink_bounds(pixels.as_ptr().cast(), b.as_mut_ptr()) };
        assert_eq!(b, [-108., -190., 128., 38.]);
    }

    #[test]
    fn fallback_discards_only_retired_canvas_receipts() {
        let frame = ResultFrame {
            epoch: 3,
            seq: 8,
            ink: [-2., -20., 6., 0.],
            submitted: 1.,
            wall: 2.,
            draw: 0.5,
            draws: 5,
            width: 1200,
            height: 600,
        };
        for web in [11, 12] {
            xq_metal_receipt(web, &frame, Slice::default());
        }
        post(Event::Lost(11));
        discard_page(11);
        let Some(Event::Metal(12, r)) = next() else {
            panic!("另一块屏幕的帧回执应保留")
        };
        assert_eq!((r.epoch, r.seq, r.width, r.height), (3, 8, 1200, 600));
        assert_eq!(r.ink.unwrap().bottom, 0.);
        assert!(r.capture.is_none() && next().is_none());
    }
}
