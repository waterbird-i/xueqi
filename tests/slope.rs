use std::time::Instant;
use xueqi_rust::{
    geometry::{Area, Point},
    particles::{CLUMP, Particles, Weather},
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
fn shallow_sweeps_at_multiple_depths_and_rates() {
    let mut worst = 0_f64;
    for h in [14., 65., 250.] {
        for hz in [15, 30, 60, 120, 240] {
            for inset in [4., h - 2.] {
                let mut l = Ledges::new(Area::full(1400., 800.));
                let mut stroke = Stroke::default();
                let mut play = Play::default();
                let mut p = Particles::new(14000, 38298);
                l.ground.max_h = 480.;
                l.ground.h.fill(h as f32);
                let before = l.ground.actual_mass();
                let dt = 1. / hz as f64;
                let mut max_depth = vec![];
                let now = Instant::now();
                for pass in 0..2 {
                    let initial = l.ground.h.clone();
                    for i in 0..=hz {
                        let x = 260. + 800. * i as f64 * dt;
                        stroke.sample(
                            Some(Point::new(
                                x,
                                800. - h + inset + if pass == 1 && inset == 4. { 6. } else { 0. },
                            )),
                            dt,
                            &mut l,
                            &mut play,
                            &mut p,
                        );
                    }
                    let debit = initial
                        .iter()
                        .zip(&l.ground.h)
                        .map(|(a, b)| (a - b) as f64)
                        .fold(0., f64::max);
                    max_depth.push(debit);
                    worst = worst.max((debit - 6.).abs());
                    stroke.reset();
                }
                let us = now.elapsed().as_secs_f64() * 1e6 / (2 * hz) as f64;
                let cut = before - l.ground.actual_mass();
                let flying = p
                    .items
                    .iter()
                    .filter(|v| v.kind == CLUMP)
                    .map(|v| v.mass as f64)
                    .sum::<f64>();
                println!(
                    "depth={h} hz={hz} inset={inset} cuts={max_depth:?} skim={cut:.1} flying={flying:.1} us/frame={us:.1}"
                );
                assert!(play.stacks.is_empty() && flying <= cut + 0.01);
                {
                    assert!(flying > cut * 0.97);
                    for i in 0..120 {
                        p.step(
                            1. / 60.,
                            &mut l,
                            Weather {
                                time: i as f64 / 60.,
                                wind: 0.,
                                cursor: None,
                                deposit: 0.,
                            },
                        );
                        l.ground.relax(1. / 60., &mut vec![]);
                    }
                    let remaining = before - l.ground.actual_mass();
                    println!(
                        "settled depth={h} hz={hz} inset={inset} residual={remaining:.3} maxRise={:.2}",
                        l.ground.peak - h
                    );
                    assert!(remaining >= -0.5 && remaining < cut * 0.03 && l.ground.peak < h + 10.);
                }
            }
        }
    }
    assert!(worst < 2.01, "abs deviation {worst}");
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
