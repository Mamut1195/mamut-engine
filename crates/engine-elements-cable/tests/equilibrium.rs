//! Equilibrium paths against exact trusses, nets by hand, and published examples.
use engine_core::math;
use engine_elements_cable::bar::{Acts, Bar};
use engine_elements_cable::catenary::Cable;
use engine_elements_cable::equilibrium::*;
use engine_elements_cable::network::{Member, Network, Node, Part};
use engine_linalg::ReferenceBackend;

type V = [f64; 3];

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} vs {expected}, off by {:e}",
        (actual - expected).abs()
    );
}

fn norm(a: V) -> f64 {
    math::sqrt(a.iter().map(|v| v * v).sum())
}

fn between(nodes: &[Node], a: usize, b: usize) -> f64 {
    let (p, q) = (nodes[a].position, nodes[b].position);
    norm(std::array::from_fn(|i| q[i] - p[i]))
}

/// Bars without force in the model.
fn truss(nodes: Vec<Node>, bars: &[[usize; 2]], ea: f64) -> Network {
    let members = bars
        .iter()
        .map(|&[a, b]| {
            let bar = Bar::new(between(&nodes, a, b), ea).unwrap();
            Member::new([a, b], Part::Bar(bar))
        })
        .collect();
    Network::new(nodes, members).unwrap()
}

/// Supports around an apex loaded downward by `load`, joined to it by equal bars.
fn cone(supports: &[V], apex: f64, load: f64, ea: f64) -> Network {
    let mut nodes: Vec<Node> = supports.iter().map(|p| Node::support(*p)).collect();
    let mut top = Node::free([0.0, 0.0, apex]);
    top.variable_load = [0.0, 0.0, -load];
    nodes.push(top);
    let n = supports.len();
    let bars: Vec<[usize; 2]> = (0..n).map(|i| [i, n]).collect();
    truss(nodes, &bars, ea)
}

fn arc(step: f64, max_step: f64, steps: usize, load_range: [f64; 2]) -> ArcLength {
    ArcLength {
        start: Start::Loading,
        step,
        max_step,
        steps,
        load_range,
    }
}

/// Two bars from (∓b, 0, h), held out of their plane: `P(w) = 2 EA (1/l − 1/L)(h − w)`.
fn von_mises(b: f64, h: f64, ea: f64) -> Network {
    let mut nodes = vec![
        Node::support([-b, 0.0, 0.0]),
        Node::support([b, 0.0, 0.0]),
        Node::free([0.0, 0.0, h]),
    ];
    nodes[2].fixed[1] = true;
    nodes[2].variable_load = [0.0, 0.0, -1.0];
    truss(nodes, &[[0, 2], [1, 2]], ea)
}

#[test]
fn shallow_von_mises_truss_is_exact_through_the_snap() {
    let (b, h, ea) = (5.0, 0.5, 2e6);
    let net = von_mises(b, h, ea);
    let long = math::hypot(b, h);
    let exact = |w: f64| 2.0 * ea * (1.0 / math::hypot(b, h - w) - 1.0 / long) * (h - w);
    let options = Newton::default();
    let limits = [f64::NEG_INFINITY, 1000.0];
    let path = follow_arc(
        &net,
        &mut ReferenceBackend,
        (&[0.0; 2], 0.0),
        &arc(0.02, 0.05, 200, limits),
        &options,
    )
    .unwrap();
    assert!(path.stopped.is_none());
    assert!(path.points.last().unwrap().displacements[1] < -2.0 * h);
    for point in &path.points {
        close(point.load_factor, exact(-point.displacements[1]), 1e-8 * ea);
        assert_eq!(point.displacements[0], 0.0);
    }
    // dP/dw = 0 where l³ = L b².
    let l = math::cbrt(long * b * b);
    let up = math::sqrt(l * l - b * b);
    assert_eq!(path.critical.len(), 2);
    for (critical, side) in path.critical.iter().zip([up, -up]) {
        assert_eq!(critical.kind, CriticalKind::Limit);
        assert_eq!(critical.multiplicity, 1);
        close(critical.point.displacements[1], side - h, 1e-7);
        close(critical.point.load_factor, exact(h - side), 1e-7);
        close(critical.mode[1].abs(), 1.0, 1e-12);
    }
    // Control of the displacement gives the same curve.
    let control = DisplacementTargets {
        unknown: net.unknown(2, 2).unwrap(),
        targets: vec![-0.2, -0.5, -0.7, -1.1],
    };
    let path = follow_displacement(
        &net,
        &mut ReferenceBackend,
        (&[0.0; 2], 0.0),
        &control,
        &options,
    );
    for (point, target) in path.unwrap().points[1..].iter().zip(&control.targets) {
        assert_eq!(point.displacements[1], *target);
        close(point.load_factor, exact(-target), 1e-6);
    }
    // Under load control it jumps over the limit to the inverted truss.
    let top = exact(h - up);
    let path = follow_loads(
        &net,
        &mut ReferenceBackend,
        &[0.0; 2],
        &[0.5 * top, 0.9 * top, 0.99 * top, 1.01 * top],
        &options,
    );
    let points = path.unwrap().points;
    assert!(-points[2].displacements[1] < h - up);
    let w = -points[3].displacements[1];
    assert!(w > 2.0 * h);
    close(exact(w), 1.01 * top, 1e-6);
    assert_eq!(points[3].negative, 0);
    // Only the last step passes the limit.
    let passes = |i: usize| {
        passes_critical(
            &net,
            &mut ReferenceBackend,
            &points[i],
            &points[i + 1],
            &options,
        )
        .unwrap()
    };
    assert_eq!(
        [0, 1, 2].map(passes),
        [Some(false), Some(false), Some(true)]
    );
}

/// A steep truss bends to one side before the limit. By hand, the lateral stiffness
/// `2 [EA/L cos²α + N/l sin²α]` is zero where `l³ = L (h − w)²`.
#[test]
fn steep_von_mises_truss_bifurcates() {
    let (b, h, ea) = (1.0, 3.0, 1e6);
    let net = von_mises(b, h, ea);
    let long = math::hypot(b, h);
    let options = Newton::default();
    let mut steps = arc(0.05, 0.1, 40, [f64::NEG_INFINITY, f64::INFINITY]);
    let start = (&[0.0; 2][..], 0.0);
    let path = follow_arc(&net, &mut ReferenceBackend, start, &steps, &options).unwrap();
    let critical = path.critical[0].clone();
    assert_eq!(critical.kind, CriticalKind::Bifurcation);
    close(critical.mode[0].abs(), 1.0, 1e-9);
    // Height by bisection of the condition.
    let (mut low, mut high) = (2.0, 3.0);
    for _ in 0..100 {
        let z = 0.5 * (low + high);
        if math::powi(math::hypot(b, z), 3) > long * z * z {
            high = z;
        } else {
            low = z;
        }
    }
    close(h + critical.point.displacements[1], low, 1e-8);
    // The other path leaves along the mode, to either side, and carries less.
    for sign in [1.0, -1.0] {
        steps.start = Start::Along(critical.mode.iter().map(|v| sign * v).collect());
        steps.steps = 10;
        let at = (
            &critical.point.displacements[..],
            critical.point.load_factor,
        );
        let path = follow_arc(&net, &mut ReferenceBackend, at, &steps, &options).unwrap();
        let last = path.points.last().unwrap();
        assert!(sign * critical.mode[0] * last.displacements[0] > 0.3);
        assert!(last.load_factor < critical.point.load_factor);
        // Equilibrium of the apex by hand.
        let [x, z] = [last.displacements[0], h + last.displacements[1]];
        let mut force = [0.0, -last.load_factor];
        for side in [-b, b] {
            let l = math::hypot(x - side, z);
            let n = ea * (l - long) / long;
            force[0] -= n * (x - side) / l;
            force[1] -= n * z / l;
        }
        close(math::hypot(force[0], force[1]), 0.0, 1e-9 * ea);
    }
}

#[test]
fn newton_converges_quadratically() {
    // A guyed mast: a bar on a hinge, held by cables at uneven anchors, under a side load.
    let ea = 2e7;
    let mut nodes = vec![
        Node::support([0.0; 3]),
        Node::support([25.0, 3.0, 0.0]),
        Node::support([-14.0, 22.0, 1.0]),
        Node::support([-12.0, -20.0, -2.0]),
        Node::free([0.0, 0.0, 30.0]),
    ];
    nodes[4].variable_load = [30e3, 12e3, -20e3];
    let mut members = vec![Member::new([0, 4], Part::Bar(Bar::new(30.0, 4e8).unwrap()))];
    for i in 1..4 {
        let length = 0.998 * between(&nodes, i, 4);
        let cable = Cable::new(length, ea, [0.0, 0.0, -12.0]).unwrap();
        members.push(Member::new([i, 4], Part::Cable(cable)));
    }
    let net = Network::new(nodes, members).unwrap();
    let options = Newton {
        tolerance: 1e-13,
        max_iterations: 30,
    };
    let path = follow_loads(
        &net,
        &mut ReferenceBackend,
        &[0.0; 3],
        &[0.0, 1.0],
        &options,
    )
    .unwrap();
    let r = &path.points[1].residuals;
    // Once near, each residual is of the order of the square of the last one.
    let near: Vec<f64> = r
        .iter()
        .copied()
        .filter(|r| (1e-9..0.05).contains(r))
        .collect();
    assert!(near.len() >= 2, "{r:?}");
    for pair in near.windows(2) {
        let order = math::ln(pair[1]) / math::ln(pair[0]);
        assert!(order > 1.7, "{r:?}");
    }
    assert!(r.len() <= 8, "{r:?}");
    // Loads and reactions balance: 30, 12, −20 kN and the weight of the cables.
    let last = &path.points[1];
    let sum = net.reactions(&last.displacements, 1.0).unwrap();
    let sum: V = std::array::from_fn(|i| sum.iter().map(|r| r[i]).sum());
    let weight: f64 = (1..4)
        .map(|i| 0.998 * between(net.nodes(), i, 4) * 12.0)
        .sum();
    for (sum, load) in sum.into_iter().zip([30e3, 12e3, -20e3 - weight]) {
        close(sum, -load, 1e-6);
    }
}

/// Flat square net of four strings with force T₀, load P at the middle: by hand
/// `P = 4 N w/l` with `l = √(a² + w²)` and `N = T₀ + EA (l − a)/L`.
#[test]
fn symmetric_flat_net_by_hand() {
    let (a, ea) = (10.0, 5e6);
    for pretension in [0.0, 20e3] {
        let mut nodes: Vec<Node> = [[a, 0.0], [0.0, a], [-a, 0.0], [0.0, -a]]
            .iter()
            .map(|p| Node::support([p[0], p[1], 2.0]))
            .collect();
        nodes.push(Node::free([0.0, 0.0, 2.0]));
        nodes[4].variable_load = [0.0, 0.0, -1.0];
        let string = Bar::with_force_at(a, pretension, ea)
            .unwrap()
            .acting(Acts::Tension);
        let members = (0..4)
            .map(|i| Member::new([i, 4], Part::Bar(string)))
            .collect();
        let net = Network::new(nodes, members).unwrap();
        let loads = [500.0, 20e3];
        let path = follow_loads(
            &net,
            &mut ReferenceBackend,
            &[0.0; 3],
            &loads,
            &Newton::default(),
        );
        for (point, load) in path.unwrap().points.iter().zip(loads) {
            let w = -point.displacements[2];
            let l = math::hypot(a, w);
            let force = ea * (l - string.unstressed_length()) / string.unstressed_length();
            close(4.0 * force * w / l, load, 1e-6 * load);
            assert!(w > 0.0);
        }
    }
}

#[test]
fn slack_ties_and_loose_struts() {
    // A mass between two ties: pulled to one side, the other tie lets go.
    let mut nodes = vec![
        Node::support([0.0; 3]),
        Node::support([10.0, 0.0, 0.0]),
        Node::free([5.0, 0.0, 0.0]),
    ];
    nodes[2].fixed = [false, true, true];
    nodes[2].variable_load = [9e3, 0.0, 0.0];
    let ea = 1e6;
    for (acts, force) in [(Acts::Tension, 1e3), (Acts::Compression, -1e3)] {
        let part = Part::Bar(Bar::with_force_at(5.0, force, ea).unwrap().acting(acts));
        let members = vec![Member::new([0, 2], part), Member::new([1, 2], part)];
        let net = Network::new(nodes.clone(), members).unwrap();
        let path = follow_loads(
            &net,
            &mut ReferenceBackend,
            &[0.0],
            &[0.1, 1.0],
            &Newton::default(),
        );
        let points = path.unwrap().points;
        // Both work for 900 N, one for 9 kN.
        let k = ea / (5.0 / (1.0 + force / ea));
        close(points[0].displacements[0], 900.0 / (2.0 * k), 1e-9);
        close(points[1].displacements[0], (9e3 - 1e3) / k, 1e-9);
        let axial = net.forces(&points[1].displacements, 1.0).unwrap();
        close(
            axial[0].axial[1].min(axial[1].axial[0]),
            if force > 0.0 { 0.0 } else { -9e3 },
            1e-5,
        );
        close(
            axial[0].axial[1].max(axial[1].axial[0]),
            if force > 0.0 { 9e3 } else { 0.0 },
            1e-5,
        );
    }
}

/// Two ways of dividing a cable are the same cable, also under a variable load of wind.
#[test]
fn a_divided_cable_is_the_same_cable() {
    let (load, wind) = ([0.0, 0.0, -25.0], [0.0, 40.0, 0.0]);
    let whole = Cable::new(130.0, 2e7, [0.0, 40.0, -25.0]).unwrap();
    let whole = whole.hang([120.0, 5.0, 14.0]).unwrap();
    let cuts = [0.0, 31.0, 58.0, 104.0, 130.0];
    let mut nodes = vec![Node::support([0.0; 3])];
    let mut members = Vec::new();
    for i in 1..5 {
        let part = Cable::new(cuts[i] - cuts[i - 1], 2e7, load).unwrap();
        let mut member = Member::new([i - 1, i], Part::Cable(part));
        member.variable_load = wind;
        members.push(member);
        let s = cuts[i] / 130.0;
        nodes.push(Node::free([120.0 * s, 5.0 * s, 14.0 * s]));
    }
    nodes[4].fixed = [true; 3];
    let net = Network::new(nodes, members).unwrap();
    let start = vec![0.0; 9];
    let path = follow_loads(
        &net,
        &mut ReferenceBackend,
        &start,
        &[1.0],
        &Newton::default(),
    )
    .unwrap();
    let at = net.displacements(&path.points[0].displacements).unwrap();
    for i in 1..4 {
        let point = whole.point(cuts[i] / 130.0).unwrap().position;
        for axis in 0..3 {
            close(
                net.nodes()[i].position[axis] + at[i][axis],
                point[axis],
                1e-8,
            );
        }
    }
    // The arc passes through the same state, which checks the rate of the load of the members.
    let calm = follow_loads(
        &net,
        &mut ReferenceBackend,
        &start,
        &[0.0],
        &Newton::default(),
    )
    .unwrap();
    let from = (&calm.points[0].displacements[..], 0.0);
    let arc = arc(1.0, 5.0, 100, [-1.0, 1.0]);
    let blown = follow_arc(&net, &mut ReferenceBackend, from, &arc, &Newton::default()).unwrap();
    assert!(blown.stopped.is_none() && blown.critical.is_empty());
    let last = blown.points.last().unwrap();
    assert!(last.residuals.len() <= 7, "{:?}", last.residuals);
    let same = follow_loads(
        &net,
        &mut ReferenceBackend,
        &start,
        &[last.load_factor],
        &Newton::default(),
    );
    for (a, b) in last
        .displacements
        .iter()
        .zip(&same.unwrap().points[0].displacements)
    {
        close(*a, *b, 1e-7);
    }
}

/// NASA, Hrinda, "Snap-Through Instability Patterns in Truss Structures": the limit of the
/// four- and eight-bar trusses. Displacements in inches, forces in pounds. The text loads the
/// first with 1e4 lb, but its factors are those of 1e5: `P ≈ 0.385/2 · 4 EA (h/L)³ = 55 kip`.
#[test]
fn published_shallow_trusses() {
    let four = [
        [100.0, 20.0, 0.0],
        [100.0, -20.0, 0.0],
        [-100.0, 20.0, 0.0],
        [-100.0, -20.0, 0.0],
    ];
    let eight: Vec<V> = (0..8)
        .map(|i| {
            let (s, c) = math::sin_cos(f64::from(i) * std::f64::consts::FRAC_PI_4);
            [500.0 * c, 500.0 * s, 0.0]
        })
        .collect();
    // Load, stiffness, and rows of the tables: load factor and displacement.
    let four = (
        cone(&four, 20.0, 1e5, 1e7),
        [(0.56, -8.66), (-0.56, -31.39)],
    );
    let eight = (
        cone(&eight, 40.0, 1e3, 1e5),
        [(0.0783, -16.75), (-0.0783, -62.76)],
    );
    for (net, rows) in [four, eight] {
        let steps = arc(1.0, 2.0, 100, [-1.0, 0.9]);
        let path = follow_arc(
            &net,
            &mut ReferenceBackend,
            (&[0.0; 3], 0.0),
            &steps,
            &Newton::default(),
        );
        let path = path.unwrap();
        let limits: Vec<_> = path
            .critical
            .iter()
            .filter(|c| c.kind == CriticalKind::Limit)
            .collect();
        assert_eq!(limits.len(), 2);
        for (critical, (load, w)) in limits.iter().zip(rows) {
            close(critical.point.load_factor, load, 0.01 * f64::abs(load));
            // The tables give the nearest computed step, and the load is flat there.
            close(critical.point.displacements[2], w, 0.4);
        }
    }
}

/// Same report, sixteen-bar truss: the model of its figure 11. The text gives 1e6 lb and later
/// 1e5; the factors are those of the first.
fn sixteen() -> Network {
    let mut nodes = vec![
        Node::support([10.0, 0.0, 0.0]),
        Node::support([0.0, 10.0, 0.0]),
        Node::support([-10.0, 0.0, 0.0]),
        Node::support([0.0, -10.0, 0.0]),
        Node::free([5.0, 5.0, 2.0]),
        Node::free([-5.0, 5.0, 2.0]),
        Node::free([-5.0, -5.0, 2.0]),
        Node::free([5.0, -5.0, 2.0]),
        Node::free([0.0, 0.0, 4.0]),
    ];
    nodes[8].variable_load = [0.0, 0.0, -1e6];
    let bars = [
        [0, 4],
        [1, 4],
        [1, 5],
        [2, 5],
        [2, 6],
        [3, 6],
        [3, 7],
        [0, 7],
        [4, 5],
        [5, 6],
        [6, 7],
        [7, 4],
        [4, 8],
        [5, 8],
        [6, 8],
        [7, 8],
    ];
    truss(nodes, &bars, 1e7)
}

#[test]
fn published_sixteen_bar_truss_through_every_snap_back() {
    let net = sixteen();
    let steps = arc(0.05, 0.1, 600, [-1.0, 1.0]);
    let start = (&[0.0; 15][..], 0.0);
    let path = follow_arc(
        &net,
        &mut ReferenceBackend,
        start,
        &steps,
        &Newton::default(),
    )
    .unwrap();
    assert!(path.stopped.is_none());
    let limits: Vec<_> = (path.critical.iter())
        .filter(|c| c.kind == CriticalKind::Limit)
        .map(|c| [c.point.load_factor, c.point.displacements[14]])
        .collect();
    // Table 3, points 1, 2, and 4 to 9: load factor and displacement of the apex. The report
    // gives the computed step nearest to each limit, where the load is flat.
    let table = [
        [0.096, -0.97],
        [-0.096, -3.09],
        [0.321, -5.65],
        [-0.094, -5.37],
        [0.093, -2.52],
        [-0.320, -2.30],
        [0.096, -4.98],
        [-0.095, -6.91],
    ];
    assert_eq!(limits.len(), table.len());
    for (found, row) in limits.iter().zip(table) {
        close(found[0], row[0], 0.0015);
        close(found[1], row[1], 0.12);
    }
    // The path is symmetric about the inverted truss: w → −8 − w, λ → −λ.
    for (a, b) in limits.iter().zip(limits.iter().rev()) {
        close(a[0], -b[0], 1e-9);
        close(a[1], -8.0 - b[1], 1e-6);
    }
    // Point 10 is on the last branch.
    let after = path
        .points
        .iter()
        .rposition(|p| p.displacements[14] > -10.05)
        .unwrap();
    let [a, b] = [&path.points[after], &path.points[after + 1]];
    let part = (-10.05 - a.displacements[14]) / (b.displacements[14] - a.displacements[14]);
    close(
        a.load_factor + part * (b.load_factor - a.load_factor),
        0.782,
        0.005,
    );
}

#[test]
fn invalid_nets_and_steps() {
    let bar = Part::Bar(Bar::new(5.0, 1e6).unwrap());
    let nodes = || vec![Node::support([0.0; 3]), Node::free([5.0, 0.0, 0.0])];
    let code = |nodes, members| Network::new(nodes, members).unwrap_err().code;
    assert_eq!(code(nodes(), vec![Member::new([0, 2], bar)]), "ENG-E-0010");
    assert_eq!(code(nodes(), vec![Member::new([1, 1], bar)]), "ENG-E-0010");
    assert_eq!(code(nodes(), vec![]), "ENG-E-0010");
    let mut moved = nodes();
    moved[1].settlement = [0.0, 0.1, 0.0];
    assert_eq!(code(moved, vec![Member::new([0, 1], bar)]), "ENG-E-0010");

    let net = von_mises(5.0, 0.5, 1e6);
    let options = Newton::default();
    let wrong = follow_loads(&net, &mut ReferenceBackend, &[0.0], &[1.0], &options);
    assert_eq!(wrong.unwrap_err().code, "ENG-E-0010");
    let wrong = arc(0.0, 1.0, 5, [0.0, 1.0]);
    let wrong = follow_arc(
        &net,
        &mut ReferenceBackend,
        (&[0.0; 2], 0.0),
        &wrong,
        &options,
    );
    assert_eq!(wrong.unwrap_err().code, "ENG-E-0010");
    // A settlement of a support is a change of shape: both bars shorten or stretch alike.
    let mut nodes = net.nodes().to_vec();
    nodes[1].settlement = [-0.02, 0.0, 0.0];
    let net = Network::new(nodes, net.members().to_vec()).unwrap();
    let path = follow_loads(&net, &mut ReferenceBackend, &[0.0; 2], &[0.0], &options).unwrap();
    let long = math::hypot(5.0, 0.5);
    let up = math::sqrt(long * long - 4.99 * 4.99);
    close(path.points[0].displacements[0], -0.01, 1e-9);
    close(path.points[0].displacements[1], up - 0.5, 1e-9);
}
