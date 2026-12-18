use std::time::Instant;
use xueqi_rust::{
    geometry::{Area, Point, Rect, Window},
    particles::{CLUMP, POWDER, Particles, Weather},
    play::Play,
    snow::{CELL, Ledges, Roof},
    stroke::Stroke,
};
fn differential(g: &Roof) -> f64 {
    let t = g.spans[1];
    [t.first, t.limit]
        .into_iter()
        .map(|i| ((g.h[i - 1] - g.drop[i - 1]) - (g.h[i] - g.drop[i])).abs() as f64)
        .fold(0., f64::max)
}
#[test]
fn deep_edges_settle_on_both_sides_and_conserve() {
    let mut worst = 0_f64;
    for hz in [15, 60, 120] {
        for (l, r) in [(12., 105.), (105., 12.)] {
            let mut world = Ledges::new(Area::full(1800., 1169.).with_dock(522., 756., 72.));
            let g = &mut world.ground;
            g.max_h = 500.;
            for (span, depth) in g.spans.iter().zip([l, 272., r]) {
                g.h[span.first..span.limit].fill(depth);
            }
            let mass = g.actual_mass();
            let before = differential(g);
            let now = Instant::now();
            let dt = 1. / hz as f64;
            let mut after_one = 0.;
            for n in 0..hz * 4 {
                g.relax(dt, &mut vec![]);
                if n == hz - 1 {
                    after_one = differential(g);
                }
            }
            let delta = g.actual_mass() + g.in_flight() - mass;
            let slope = g
                .h
                .windows(2)
                .enumerate()
                .map(|(i, p)| (((p[0] - g.drop[i]) - (p[1] - g.drop[i + 1])) as f64).abs() / CELL)
                .fold(0., f64::max);
            println!(
                "sides={l}/{r} hz={hz} edge={before:.2}->{after_one:.2}->{:.2} maxSlope={slope:.3} massError={delta:.4} elapsed_us/frame={:.1}",
                differential(g),
                now.elapsed().as_secs_f64() * 1e6 / (hz * 4) as f64
            );
            worst = worst.max(slope);
            assert!(delta.abs() < mass * 0.00005);
        }
    }
    assert!(worst < 1.1, "max slope {worst}");
}
#[test]
fn fast_sweeps_stay_on_the_dock_segment() {
    for dir in [-1., 1.] {
        let mut l = Ledges::new(Area::full(1400., 800.).with_dock(500., 400., 60.));
        l.ground.h.fill(100.);
        let mut stroke = Stroke::default();
        let mut play = Play::default();
        let mut p = Particles::new(14000, 38298);
        for i in 0..=8 {
            stroke.sample(
                Some(Point::new(700. + dir * i as f64 * 24.5, 730.)),
                1. / 60.,
                &mut l,
                &mut play,
                &mut p,
            );
        }
        let g = &l.ground;
        let dock = g.spans[1];
        let edge = if dir > 0. {
            dock.limit - 5
        } else {
            dock.first + 4
        };
        assert!(g.h[edge] < 100.);
        for side in [g.spans[0], g.spans[2]] {
            for i in side.first..side.limit {
                assert_eq!(g.h[i], 100., "dir={dir} x={}", g.col(i));
            }
        }
    }
}

#[test]
fn fast_sweeps_do_not_reach_across_a_narrow_cover() {
    for dir in [-1., 1.] {
        let mut l = Ledges::new(Area::full(1400., 800.));
        let back = Window {
            id: 1,
            rect: Rect::new(100., 450., 1200., 200.),
            z: 1,
        };
        let front = Window {
            id: 2,
            rect: Rect::new(699., 350., 2., 200.),
            z: 0,
        };
        l.sync(&[front, back], 0., l.area, 80., 200., &mut vec![]);
        l.roof_mut(1).unwrap().h.fill(40.);
        let mut stroke = Stroke::default();
        let mut play = Play::default();
        let mut p = Particles::new(14000, 38298);
        for i in 0..=8 {
            stroke.sample(
                Some(Point::new(700. - dir * (202.5 - i as f64 * 25.), 448.)),
                1. / 60.,
                &mut l,
                &mut play,
                &mut p,
            );
        }
        let r = l.roof(1).unwrap();
        assert!(r.height(600. - dir * 10.) < 40.);
        assert_eq!(r.height(600.), 40.);
        assert_eq!(r.height(600. + dir * CELL), 40.);
    }
}

#[test]
fn fast_sweeps_limit_slope_and_clear_in_stages() {
    for depth in [4., 8., 40., 80.] {
        for window in [false, true] {
            for above in [5., depth / 2., depth - 1.] {
                let mut l = Ledges::new(Area::full(1400., 800.));
                let back = Window {
                    id: 1,
                    rect: Rect::new(40., 450., 1320., 200.),
                    z: 0,
                };
                if window {
                    l.sync(&[back], 0., l.area, 100., 200., &mut vec![]);
                }
                let id = u64::from(window);
                let r = l.roof_mut(id).unwrap();
                r.h.fill(depth as f32);
                let mut stroke = Stroke::default();
                let mut play = Play::default();
                let mut p = Particles::new(14000, 38298);
                let dt = 1. / 60.;
                let y = r.y - above;
                let start = ((400. - r.x) / CELL) as usize;
                let limit = ((800. - r.x) / CELL) as usize;
                for pass in 1..=3 {
                    let mut worst = 0_f32;
                    for i in 0..=84 {
                        let dx = i as f64 * 25.;
                        let cursor = (i <= 24)
                            .then(|| Point::new(if pass == 2 { 900. - dx } else { 300. + dx }, y));
                        stroke.sample(cursor, dt, &mut l, &mut play, &mut p);
                        p.step(
                            dt,
                            &mut l,
                            Weather {
                                time: i as f64 * dt,
                                wind: 0.,
                                cursor: None,
                                deposit: 0.,
                            },
                        );
                        let r = l.roof_mut(id).unwrap();
                        r.relax(dt, &mut vec![]);
                        let left = start - 80;
                        let right = limit + 80;
                        worst = r.h[left..right]
                            .windows(2)
                            .map(|p| (p[0] - p[1]).abs() / CELL as f32)
                            .fold(worst, f32::max);
                    }
                    let r = l.roof(id).unwrap();
                    let mean = r.h[start..limit].iter().map(|&h| h as f64).sum::<f64>()
                        / (limit - start) as f64;
                    let center = r.height(600. - r.x);
                    println!(
                        "depth={depth} window={window} above={above} pass={pass} center={center:.6} mean={mean:.6} slope={worst:.6}"
                    );
                    assert_eq!(p.counts[CLUMP as usize], 0);
                    assert!(worst <= 0.50001, "slope={worst}");
                    assert!(play.stacks.is_empty());
                    if depth <= 8. {
                        assert!(center < 0.1 && mean < 0.1);
                        break;
                    }
                    let target = if depth == 40. {
                        [16., 6.4, 0.]
                    } else {
                        [32., 12.8, 4.8]
                    };
                    assert!((center - target[pass - 1]).abs() < 0.1);
                    if above != 5. {
                        break;
                    }
                }
            }
        }
    }
}

#[test]
fn fast_sweeps_scale_with_speed_and_share_one_budget_on_reversal() {
    for hz in [15, 30, 60, 120, 240] {
        for speed in [400., 600., 800., 1200., 1500., 2400.] {
            let mut l = Ledges::new(Area::full(1400., 800.));
            l.ground.h.fill(40.);
            let mut stroke = Stroke::default();
            let mut play = Play::default();
            let mut p = Particles::new(14000, 38298);
            let frames = (600. * hz as f64 / speed).round() as usize;
            let dt = 600. / (frames as f64 * speed);
            let expected = 40. * (1. - ((speed - 310.) / 1550.).clamp(0.045, 0.6));
            for i in 0..=frames * 2 {
                let x = 900. - i.abs_diff(frames) as f64 * speed * dt;
                stroke.sample(Some(Point::new(x, 795.)), dt, &mut l, &mut play, &mut p);
                if i == frames {
                    assert!((l.ground.height(600.) - expected).abs() < 0.01);
                    // 模拟回落的雪。同一笔折返时不能再次扣除已用额度。
                    l.ground.h[(600. / CELL) as usize] += 1.;
                }
            }
            assert!((l.ground.height(600.) - expected - 1.).abs() < 0.01);
            assert!(p.counts[CLUMP as usize] > 0 && p.counts[POWDER as usize] > 0);
            assert!(play.stacks.is_empty());
        }
    }
}

#[test]
fn storm_keeps_edges_stable_after_snow_stops() {
    use xueqi_rust::{
        scene::{Command, Scene},
        settings::Settings,
    };
    for fps in [15, 60] {
        let a = Area::full(1800., 1169.).with_dock(522., 756., 72.);
        let mut s = Scene::new(a, Settings::default(), 38298, true, false);
        s.settings.dodo = false;
        s.settings.snowfall = 0.;
        s.command(Command::Bury);
        let mut worst = 0_f64;
        let mut jitter = 0_f64;
        let mut last = 0_f64;
        let start = Instant::now();
        for n in 1..=fps * 27 {
            s.step(1. / fps as f64, a, &[], None);
            let g = &s.ledges.ground;
            let edge = differential(g);
            if n >= fps * 15 {
                worst = worst.max(edge);
            }
            if n >= fps * 25 {
                jitter = jitter.max((edge - last).abs());
            }
            last = edge;
            if n % fps == 0 && n / fps >= 8 && (n / fps % 3 == 0 || n / fps == 22) {
                let top = g.spans[1];
                println!(
                    "storm fps={fps} t={} peak={:.1} edge={edge:.2} at=[{:.1}/{:.1},{:.1}/{:.1}]",
                    n / fps,
                    g.peak,
                    g.h[top.first - 1],
                    g.h[top.first],
                    g.h[top.limit - 1],
                    g.h[top.limit]
                );
            }
        }
        println!(
            "storm fps={fps} maxEdge={worst:.2} jitter={jitter:.3} us/frame={:.2}",
            start.elapsed().as_secs_f64() * 1e6 / (fps * 27) as f64
        );
        assert!(worst < 12. && last < 8. && jitter < 3.);
    }
}
