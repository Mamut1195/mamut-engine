use super::support::{close, go, simple_beam};
use engine_analysis::dynamics::damping::ModalDamping;
use engine_analysis::dynamics::modes::ModeOptions;
use engine_analysis::dynamics::moving::{Axle, CrossingOptions, LoadPath, PathVibration};
use engine_contracts::MassKind;
use engine_core::math;
use engine_core::{MemberId, NodeId};
use std::f64::consts::PI;

const L: f64 = 12.0;
const SECTION: [f64; 4] = [30e9, 0.3, 9e-3, 2500.0];

fn line(bars: u32) -> Vec<MemberId> {
    (1..=bars).map(MemberId).collect()
}

#[test]
fn influence_lines_and_trains_of_a_simple_beam() {
    let mut built = simple_beam(L, 4, SECTION);
    let axles = [
        Axle {
            offset: 0.0,
            force: 60e3,
        },
        Axle {
            offset: 1.3,
            force: 100e3,
        },
        Axle {
            offset: 5.0,
            force: 100e3,
        },
    ];
    let responses = built.view(|system, model| {
        let path = LoadPath::new(system, model.members, &line(4), [0.0, -1.0, 0.0], 0.5);
        let mut path = path.unwrap();
        path.read_at(MemberId(4), 0.37);
        path.influence(system, model, None, None, &mut go).unwrap()
    });
    // Section at 4.5 m, in the middle of the second bar.
    let (x, bar) = (4.5, MemberId(2));
    let triangle = |s: f64| {
        if s < x {
            s * (L - x) / L
        } else {
            x * (L - s) / L
        }
    };
    let moments = responses.section_lines(bar, 0.5).unwrap();
    let left = responses.reaction_lines(NodeId(1)).unwrap();
    assert_eq!(moments.len(), 25);
    for (i, m) in moments.iter().enumerate() {
        let s = 0.5 * i as f64;
        close(m[5], triangle(s), 1e-9);
        close(left[i][1], 1.0 - s / L, 1e-12);
        // Just before the force: it has not passed the section yet.
        close(m[1].abs(), if s < x { s / L } else { 1.0 - s / L }, 1e-10);
    }
    // A section between two positions is read there, and not in the nearest one.
    let own = responses.section_lines(MemberId(4), 0.37).unwrap();
    close(own[0][5], 0.0, 1e-9);
    close(own[6][5], 3.0 * (L - 10.11) / L, 1e-9);
    let train = responses.train(&axles).unwrap();
    let [most, least] = train.responses().extremes(&mut go).unwrap();
    // By brute force over the places of the first force.
    let mut expected: f64 = 0.0;
    for i in 0..=17_000 {
        let front = f64::from(i) * 1e-3;
        let total = axles.iter().map(|a| {
            let s = front - a.offset;
            if (0.0..=L).contains(&s) {
                a.force * triangle(s)
            } else {
                0.0
            }
        });
        expected = expected.max(total.sum());
    }
    let member = |c: &engine_analysis::results::CaseResults| {
        let member = c.members.iter().find(|m| m.id == bar).unwrap();
        let station = member.stations.iter().find(|s| s.position == 0.5);
        station.unwrap().forces_local
    };
    close(member(&most)[5], expected, 1e-6 * expected);
    close(member(&least)[5], 0.0, 1e-6);
    // The greatest reaction, with the second force on the support and the last one behind.
    let r = 100e3 + 60e3 * (1.0 - 1.3 / L);
    let q = 100e3 + 100e3 * (1.0 - 3.7 / L) + 60e3 * (1.0 - 5.0 / L);
    close(most.nodes[0].reactions[1], r.max(q), 1e-6 * r);
}

#[test]
fn a_force_that_crosses_a_simple_beam_follows_the_series() {
    // u = 2F/(mL) Σ sin(nπx/L) (sin Ωt − Ω/ω sin ωt)/(ω² − Ω²), Ω = nπv/L, without damping.
    let [e, a, i, rho] = SECTION;
    let (m, force, speed) = (rho * a, 1e5, 35.0);
    let frequency = |n: f64| (n * PI / L) * (n * PI / L) * math::sqrt(e * i / m);
    let mut built = simple_beam(L, 12, SECTION);
    let vibration = PathVibration {
        modes: ModeOptions {
            count: 14,
            mass_kind: MassKind::Consistent,
        },
        damping: ModalDamping::Uniform(0.0),
    };
    let options = CrossingOptions {
        speed,
        time_step: 0.004,
        tail: 0.2,
    };
    let axle = Axle { offset: 0.0, force };
    let (u, steps) = built.view(|system, model| {
        let path = LoadPath::new(system, model.members, &line(12), [0.0, -3.0, 0.0], 0.125);
        let path = path.unwrap();
        let path = path.influence(system, model, None, Some(&vibration), &mut go);
        let path = path.unwrap();
        // The static crossing does not move the modes.
        let still = path.train(&[axle]).unwrap();
        let still = still.responses().displacements(NodeId(7)).unwrap();
        let middle = still.iter().fold(0.0, |a: f64, u| a.max(-u[1]));
        close(middle, force * L * L * L / (48.0 * e * i), 1e-9);
        let history = path.cross(&[axle], &options, &mut go).unwrap();
        let recovery = path.response(&history).unwrap();
        (recovery.displacements(NodeId(6)).unwrap(), recovery.steps())
    });
    assert_eq!(steps, 137);
    let x = 5.0;
    let leaves = L / speed;
    let scale = force * L * L * L / (48.0 * e * i);
    let mut greatest: f64 = 0.0;
    for (step, u) in u.iter().enumerate() {
        let t = 0.004 * step as f64;
        let mut expected = 0.0;
        for n in 1..60 {
            let n = f64::from(n);
            let (own, load) = (frequency(n), n * PI * speed / L);
            let at = t.min(leaves);
            let factor = 2.0 * force / (m * L) / (own * own - load * load);
            let q = factor * (math::sin(load * at) - load / own * math::sin(own * at));
            let v = factor * load * (math::cos(load * at) - math::cos(own * at));
            let after = own * (t - at);
            let q = q * math::cos(after) + v / own * math::sin(after);
            expected += q * math::sin(n * PI * x / L);
        }
        close(-u[1], expected, 1e-3 * scale);
        greatest = greatest.max(expected);
    }
    // It is far from static.
    assert!(greatest > 1.1 * scale, "{greatest} {scale}");
}

#[test]
fn a_line_with_a_gap_is_rejected() {
    let mut built = simple_beam(L, 4, SECTION);
    built.view(|system, model| {
        let fails = |line: &[u32], direction: [f64; 3], spacing: f64| {
            let line: Vec<_> = line.iter().copied().map(MemberId).collect();
            LoadPath::new(system, model.members, &line, direction, spacing)
                .unwrap_err()
                .code
        };
        let down = [0.0, -1.0, 0.0];
        assert_eq!(fails(&[1, 3], down, 1.0), "ENG-E-0010");
        assert_eq!(fails(&[1, 2, 1], down, 1.0), "ENG-E-0010");
        assert_eq!(fails(&[1, 9], down, 1.0), "ENG-E-0003");
        assert_eq!(fails(&[1], [0.0; 3], 1.0), "ENG-E-0010");
        assert_eq!(fails(&[1], down, 0.0), "ENG-E-0010");
        // From the other end the distances start there.
        let line = [4, 3, 2].map(MemberId);
        let path = LoadPath::new(system, model.members, &line, down, 3.0).unwrap();
        assert_eq!(path.positions(), &[0.0, 3.0, 6.0, 9.0]);
    });
}
