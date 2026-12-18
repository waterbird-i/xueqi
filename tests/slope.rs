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
// Frostline 57347c13 的水平匀速轨迹。独立计算原版每步的命中、取雪区间和 Float32 写回。
fn reference_cut(depth: f64, speed: f64, inset: f64) -> f64 {
    let mut heights = vec![depth as f32; (1400. / 2.5) as usize + 1];
    let frac = ((speed - 310.) / 1550.).clamp(0.045, 0.75);
    for i in 1..=(800. / 2.5) as usize {
        let x = 260. + i as f64 * 2.5;
        let h = heights[(x / 2.5) as usize] as f64;
        if h <= 0.15 || h + 6. < depth - inset {
            continue;
        }
        let first = ((x - 6.) / 2.5).floor() as usize;
        let last = ((x + 6.) / 2.5).ceil() as usize;
        for h in &mut heights[first..=last] {
            *h = (*h as f64 * (1. - frac)) as f32;
        }
    }
    heights.iter().map(|h| (depth - *h as f64) * 2.5).sum()
}

#[test]
fn fast_sweeps_match_original_across_depths_speeds_and_rates() {
    let mut minimum = f64::INFINITY;
    for depth in [14., 40., 65., 80., 250.] {
        for speed in [400., 600., 800., 1200., 1600., 2400.] {
            for inset in [4., depth - 2.] {
                let expected = reference_cut(depth, speed, inset);
                assert!(expected > 0.);
                for hz in [15, 30, 60, 120, 240] {
                    let mut l = Ledges::new(Area::full(1400., 800.));
                    let mut stroke = Stroke::default();
                    let mut play = Play::default();
                    let mut p = Particles::new(14000, 38298);
                    l.ground.max_h = 480.;
                    l.ground.h.fill(depth as f32);
                    let before = l.ground.actual_mass();
                    let frames = (800. * hz as f64 / speed).round() as usize;
                    let dt = 800. / (frames as f64 * speed);
                    for i in 0..=frames {
                        let x = 260. + 800. * i as f64 / frames as f64;
                        stroke.sample(
                            Some(Point::new(x, 800. - depth + inset)),
                            dt,
                            &mut l,
                            &mut play,
                            &mut p,
                        );
                    }
                    let cut = before - l.ground.actual_mass();
                    minimum = minimum.min(cut / expected);
                    assert!(play.stacks.is_empty());
                    assert!(p.counts[CLUMP as usize] > 0 && p.counts[POWDER as usize] > 0);
                    assert!(
                        (0.95..=1.05).contains(&(cut / expected)),
                        "depth={depth} speed={speed} hz={hz} inset={inset} cut={cut} expected={expected}"
                    );
                }
            }
        }
    }
    println!("minimum ratio to Frostline over 300 sweeps: {minimum:.6}");
}

#[test]
fn fast_sweeps_expose_thick_window_edges_after_spray_settles() {
    for depth in [40., 80.] {
        for speed in [800., 1600.] {
            let mut l = Ledges::new(Area::full(1400., 800.));
            let window = Window {
                id: 1,
                rect: Rect::new(100., 400., 1200., 250.),
                z: 0,
            };
            l.sync(&[window], 0., l.area, 100., 200., &mut vec![]);
            l.list[0].h.fill(depth);
            let mut stroke = Stroke::default();
            let mut play = Play::default();
            let mut p = Particles::new(14000, 38298);
            let dt = 1. / 60.;
            for pass in 1..=2 {
                let frames = (800. / speed / dt) as usize;
                for i in 0..=frames + 60 {
                    let cursor = (i <= frames).then(|| {
                        let dx = i as f64 * speed * dt;
                        Point::new(if pass == 1 { 300. + dx } else { 1100. - dx }, 398.)
                    });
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
                    l.list[0].relax(dt, &mut vec![]);
                }
                assert_eq!(p.counts[CLUMP as usize], 0);
                let r = &l.list[0];
                let peak = r.h[r.span(600.).columns(300., 900.)]
                    .iter()
                    .copied()
                    .fold(0., f32::max);
                println!("depth={depth} speed={speed} pass={pass} peak={peak:.3}");
                if speed >= 1600. || pass == 2 {
                    assert!(
                        peak < 1.,
                        "depth={depth} speed={speed} pass={pass} peak={peak}"
                    );
                }
            }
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
