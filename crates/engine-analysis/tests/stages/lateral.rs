//! Beams that turn over sideways, against closed forms and against the equations of a rod in
//! spatial axes, integrated here without choosing how to measure the rotations.
use super::*;
use engine_core::math;
use engine_elements_frame::RigidOffsets;
use engine_elements_frame3d::{EulerFrame3D, MomentReleases as Releases};

const PI: f64 = std::f64::consts::PI;
/// EA, GJ, EIy, and EIz: a narrow section, almost rigid in its plane.
const RIGID: [f64; 4] = [1e10, 9e3, 8e9, 3e5];
const FORK: [Dof; 4] = [Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx];
const ALL: [Dof; 6] = [Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx, Dof::Ry, Dof::Rz];
const PARTS: u32 = 16;

fn bar() -> Box<dyn Element> {
    let [ea, gj, eiy, eiz] = RIGID;
    // The depth of the beams of these tests is along −Y or Z: local y is always the global Y.
    let up = [-1e-3, 0.0, 1.0];
    let bar = EulerFrame3D::new(1.0, 1.0, ea, gj, eiy, eiz, 0.0, up, Releases::default());
    Box::new(bar.unwrap())
}

/// Bars one after another through some corners, in the plane XZ.
fn chain(corners: &[[f64; 3]], cases: &[&str]) -> (Frame, u32) {
    let mut f = Frame::new(&[], cases);
    f.second_order = true;
    let node = |f: &mut Frame, place| {
        let id = NodeId(f.model.nodes.len() as u32 + 1);
        f.model.nodes.push(Node::new(id, Dim::D3, place));
        id
    };
    let mut last = node(&mut f, corners[0]);
    for pair in corners.windows(2) {
        for i in 1..=PARTS {
            let s = f64::from(i) / f64::from(PARTS);
            let place = [0, 1, 2].map(|k| pair[0][k] + s * (pair[1][k] - pair[0][k]));
            let next = node(&mut f, place);
            push(&mut f, [last, next], bar());
            last = next;
        }
    }
    (f, last.0)
}

fn push(f: &mut Frame, nodes: [NodeId; 2], body: Box<dyn Element>) {
    let id = MemberId(f.members.len() as u32 + 1);
    f.members.push((id, nodes.to_vec(), body, None));
    f.loads.push(vec![vec![]; f.model.cases.len()]);
}

fn once(f: &Frame, factor: f64) -> Stage {
    Stage {
        id: "all".into(),
        add: f.whole(),
        loads: vec![load(0, factor, false)],
        tendons: (0..f.tendons.len()).collect(),
        ..Stage::default()
    }
}

/// Greatest factor of the first case, of the sign of `guess`, that the structure stands.
fn limit(f: &Frame, guess: f64) -> f64 {
    let stands = |factor: f64| match f.run_with(&[once(f, factor)], 1, &[], |_| ()) {
        Ok(()) => true,
        Err(e) => {
            assert_eq!(e.code.to_string(), "ENG-E-0006", "{}", e.message);
            false
        }
    };
    let (mut low, mut high) = (0.9 * guess, 1.1 * guess);
    assert!(
        stands(low) && !stands(high),
        "{guess} {} {}",
        stands(low),
        stands(high)
    );
    while (high - low).abs() > 1e-4 * guess.abs() {
        let middle = (low + high) / 2.0;
        *if stands(middle) { &mut low } else { &mut high } = middle;
    }
    low
}

#[test]
fn beams_turn_over_at_the_known_loads() {
    let l = 6.0;
    let root = math::sqrt(RIGID[1] * RIGID[3]);
    let beam = || chain(&[[0.0; 3], [l, 0.0, 0.0]], &["q"]);
    for sign in [1.0, -1.0] {
        // Uniform bending between forks: π √(EIz GJ) / L.
        let (mut f, end) = beam();
        f.support("a", 1, &FORK);
        f.support("b", end, &[Dof::Uy, Dof::Uz, Dof::Rx]);
        f.nodal(0, 1, Dof::Ry, 1.0);
        f.nodal(0, end, Dof::Ry, -1.0);
        let exact = PI * root / l;
        close(limit(&f, sign * exact), sign * exact, 3e-3);
        // Load at midspan, on the axis: 16.94 √(EIz GJ) / L².
        let (mut f, end) = beam();
        f.support("a", 1, &FORK);
        f.support("b", end, &[Dof::Uy, Dof::Uz, Dof::Rx]);
        f.nodal(0, end / 2 + 1, Dof::Uz, 1.0);
        let exact = 16.94 * root / l / l;
        close(limit(&f, sign * exact), sign * exact, 3e-3);
        // Cantilever with a load at its tip: 4.013 √(EIz GJ) / L².
        let (mut f, end) = beam();
        f.support("a", 1, &ALL);
        f.nodal(0, end, Dof::Uz, 1.0);
        let exact = 4.013 * root / l / l;
        close(limit(&f, sign * exact), sign * exact, 3e-3);
    }
}

type Vector = [f64; 3];

fn cross(a: Vector, b: Vector) -> Vector {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Determinant that is zero when a rod held at its foot, with a force and a moment at its tip,
/// can move without more load. The force acts at `arm` from the tip.
///
/// Spatial changes along the axis t, with the force n₀ and moment m₀ of before:
/// `d′ = ϑ×t`, `D ϑ′ = δm − ϑ×m₀`, `δm′ = −d′×n₀`, and δn = 0 because the load keeps its value.
fn escape(corners: &[Vector], force: Vector, moment: Vector, arm: Vector) -> f64 {
    let tip = corners[corners.len() - 1];
    let mut last = [[0.0; 3]; 3];
    for (k, row) in last.iter_mut().enumerate() {
        // Movements ϑ and δm, from a unit moment at the foot. Nothing needs d.
        let mut turn = [0.0; 3];
        let mut change = [0.0; 3];
        change[k] = 1.0;
        for pair in corners.windows(2) {
            let along: Vector = [0, 1, 2].map(|i| pair[1][i] - pair[0][i]);
            let length = math::sqrt(along.iter().map(|v| v * v).sum());
            let t = along.map(|v| v / length);
            let y = [0.0, 1.0, 0.0];
            let axes = [t, y, cross(t, y)];
            let soft = [RIGID[1], RIGID[2], RIGID[3]];
            let rate = |s: f64, turn: Vector, change: Vector| {
                let place: Vector = [0, 1, 2].map(|i| pair[0][i] + s * along[i]);
                let lever = [0, 1, 2].map(|i| tip[i] + arm[i] - place[i]);
                let first = cross(lever, force);
                let first = [0, 1, 2].map(|i| first[i] + moment[i]);
                let taken = cross(turn, first);
                let own: Vector = [0, 1, 2].map(|i| change[i] - taken[i]);
                let mut bent = [0.0; 3];
                for (axis, d) in axes.iter().zip(soft) {
                    let part: f64 = axis.iter().zip(own).map(|(a, b)| a * b).sum();
                    (0..3).for_each(|i| bent[i] += axis[i] * part / d);
                }
                (bent, cross(cross(turn, t), force).map(|v| -v))
            };
            let n = 200;
            let h = 1.0 / f64::from(n);
            for i in 0..n {
                let s = f64::from(i) * h;
                let add =
                    |a: Vector, b: Vector, f: f64| [0, 1, 2].map(|i| a[i] + f * length * b[i]);
                let a = rate(s, turn, change);
                let b = rate(
                    s + h / 2.0,
                    add(turn, a.0, h / 2.0),
                    add(change, a.1, h / 2.0),
                );
                let c = rate(
                    s + h / 2.0,
                    add(turn, b.0, h / 2.0),
                    add(change, b.1, h / 2.0),
                );
                let d = rate(s + h, add(turn, c.0, h), add(change, c.1, h));
                for (own, factor) in [(a, 1.0), (b, 2.0), (c, 2.0), (d, 1.0)] {
                    turn = add(turn, own.0, h / 6.0 * factor);
                    change = add(change, own.1, h / 6.0 * factor);
                }
            }
        }
        // At the tip, the load on its arm, and a moment that turns half as much as the node.
        let lever = cross(cross(turn, arm), force);
        let half = cross(turn, moment);
        *row = [0, 1, 2].map(|i| change[i] - lever[i] - half[i] / 2.0);
    }
    let [a, b, c] = last;
    let normal = cross(b, c);
    a[0] * normal[0] + a[1] * normal[1] + a[2] * normal[2]
}

/// First factor of the sign of `scale` where the determinant changes its own.
fn first_escape(scale: f64, value: impl Fn(f64) -> f64) -> f64 {
    let start = value(0.01 * scale);
    let step = 0.02 * scale;
    let mut low = 0.01 * scale;
    while value(low + step) * start > 0.0 {
        low += step;
        assert!((low / scale).abs() < 20.0);
    }
    let mut high = low + step;
    for _ in 0..40 {
        let middle = (low + high) / 2.0;
        *if value(middle) * start > 0.0 {
            &mut low
        } else {
            &mut high
        } = middle;
    }
    low
}

#[test]
fn a_right_angle_balances_its_moments() {
    // At the corner, the bending of a leg is the torsion of the other.
    let corners = [[0.0; 3], [0.0, 0.0, 5.0], [3.0, 0.0, 5.0]];
    let root = math::sqrt(RIGID[1] * RIGID[3]);
    for (force, moment) in [
        ([0.0, 0.0, -1.0], [0.0; 3]),
        ([1.0, 0.0, 0.0], [0.0; 3]),
        ([0.0; 3], [0.0, 1.0, 0.0]),
        ([0.7, 0.0, -1.0], [0.0, 0.8, 0.0]),
    ] {
        let (mut f, end) = chain(&corners, &["q"]);
        f.support("a", 1, &ALL);
        for (dof, value) in ALL.into_iter().zip([force, moment].concat()) {
            f.nodal(0, end, dof, value);
        }
        for sign in [1.0, -1.0] {
            let size = sign * root / 10.0;
            let exact = first_escape(size, |x| {
                let [n, m] = [force, moment].map(|v| v.map(|v| v * x));
                escape(&corners, n, m, [0.0; 3])
            });
            close(limit(&f, exact), exact, 4e-3);
        }
    }
}

#[test]
fn a_load_over_the_axis_helps_the_beam_to_turn_over() {
    // Hung from a stiff post, and with the beam on the other side of rigid arms.
    let l = 4.0;
    let size = math::sqrt(RIGID[1] * RIGID[3]) / l / l;
    let mut found = vec![];
    for height in [0.35, -0.35] {
        let corners = [[0.0; 3], [l, 0.0, 0.0]];
        let exact = first_escape(size, |x| {
            escape(&corners, [0.0, 0.0, -x], [0.0; 3], [0.0, 0.0, height])
        });
        let (mut f, end) = chain(&corners, &["q"]);
        f.support("a", 1, &ALL);
        let top = NodeId(end + 1);
        let place = [l, 0.0, height];
        f.model.nodes.push(Node::new(top, Dim::D3, place));
        let up = [1.0, 0.0, 0.0];
        let stiff = EulerFrame3D::new(1.0, 1.0, 1e10, 1e9, 1e9, 1e9, 0.0, up, Releases::default());
        push(&mut f, [NodeId(end), top], Box::new(stiff.unwrap()));
        f.nodal(0, top.0, Dof::Uz, -1.0);
        close(limit(&f, exact), exact, 4e-3);

        let (mut f, end) = chain(&corners, &["q"]);
        f.support("a", 1, &ALL);
        for node in &mut f.model.nodes {
            node.coordinates[2] += height;
        }
        for member in &mut f.members {
            let arms = [[0.0, 0.0, -height]; 2];
            member.2 = Box::new(RigidOffsets::new(bar(), arms).unwrap());
        }
        f.nodal(0, end, Dof::Uz, -1.0);
        close(limit(&f, exact), exact, 4e-3);
        found.push(exact);
    }
    assert!(found[1] > 1.15 * found[0], "{found:?}");
}

#[test]
fn a_bent_beam_pushed_aside_turns_as_its_equations() {
    // Between forks, uniform M about y and m about z: θ″ + k²θ = k² m/M, k = M/√(EIz GJ).
    let l = 6.0;
    let [_, gj, _, eiz] = RIGID;
    let root = math::sqrt(gj * eiz);
    let (mut f, end) = chain(&[[0.0; 3], [l, 0.0, 0.0]], &["q"]);
    f.support("a", 1, &FORK);
    f.support("b", end, &[Dof::Uy, Dof::Uz, Dof::Rx]);
    for (dof, value) in [(Dof::Ry, 1.0), (Dof::Rz, -1e-3)] {
        f.nodal(0, 1, dof, -value);
        f.nodal(0, end, dof, value);
    }
    for share in [0.75, -0.4] {
        let big = share * PI * root / l;
        let k = big / root;
        let case = &f.run(&[once(&f, big)], 1)[0];
        let middle = moved(case, end / 2 + 1);
        let half = k * l / 2.0;
        let ratio = -1e-3;
        close(middle[3], ratio * (1.0 - 1.0 / math::cos(half)), 6e-3);
        // The weak moment of the turned section, and the torsion at the fork.
        let weak = big * ratio / math::cos(half);
        close(force(case, PARTS as usize / 2, 1.0)[5], weak, 4e-3);
        let torque = -gj * ratio * k * math::tan(half);
        close(force(case, 1, 0.0)[3], torque, 4e-3);
        // A joint gives the same from both sides.
        for i in 0..6 {
            let [a, b] = [force(case, 5, 1.0)[i], force(case, 6, 0.0)[i]];
            assert!((a - b).abs() < 1e-6 * big.abs(), "{i}: {a} {b}");
        }
    }
}

#[test]
fn the_moment_of_a_tendon_does_not_turn_its_beam_over() {
    // One member in parts, and a tendon out of its axis with many times the critical moment.
    let l = 6.0;
    let critical = PI * math::sqrt(RIGID[1] * RIGID[3]) / l;
    let ends = [[0.0; 3], [l, 0.0, 0.0]];
    let mut f = Frame::new(&[], &["q"]);
    f.second_order = true;
    let inner = DividedMember::joint_coordinates(ends, 8);
    for (i, place) in ends.into_iter().chain(inner).enumerate() {
        let node = Node::new(NodeId(i as u32 + 1), Dim::D3, place);
        f.model.nodes.push(node);
    }
    let body = DividedMember::new(bar(), (0..8).map(|_| bar()).collect()).unwrap();
    push(&mut f, [NodeId(1), NodeId(2)], Box::new(body));
    f.members[0].1.extend((3..=9).map(NodeId));
    f.support("a", 1, &FORK);
    f.support("b", 2, &[Dof::Uy, Dof::Uz, Dof::Rx]);
    f.nodal(0, 1, Dof::Ry, 1.0);
    f.nodal(0, 2, Dof::Ry, -1.0);
    let bare = limit(&f, critical);
    close(bare, critical, 7e-3);
    // With a kink over the third part, and in two chords.
    let height = [0.3, 0.45, 0.3];
    let places = [0.0, 0.21 * l, l];
    f.tendons = vec![Tendon {
        id: "t".into(),
        segments: (0..2)
            .map(|i| Segment {
                part: MemberId(1),
                ends: [
                    [places[i], 0.0, -height[i]],
                    [places[i + 1], 0.0, -height[i + 1]],
                ],
                force: 20.0 * critical / 0.3,
            })
            .collect(),
        area: 1e-6,
        modulus: 1.0,
        bonded: true,
        pretensioned: false,
        relaxation: None,
    }];
    close(limit(&f, critical), bare, 1e-3);
    close(limit(&f, -critical), -bare, 1e-3);
}
