//! Shapes against equilibrium by hand and against the other method.
use engine_elements_cable::bar::{Acts, Bar};
use engine_elements_cable::catenary::Cable;
use engine_elements_cable::equilibrium::{follow_loads, Newton};
use engine_elements_cable::force_density::{ForceDensityNet, Joint, Target};
use engine_elements_cable::network::{Member, Network, Node, Part};
use engine_elements_cable::relaxation::Relaxation;
use engine_linalg::ReferenceBackend;

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} vs {expected}, off by {:e}",
        (actual - expected).abs()
    );
}

/// Net of 5 × 4 squares between four corners at uneven heights, with its edges free.
fn canopy() -> (Vec<Joint>, Vec<[usize; 2]>, Vec<f64>) {
    let (nx, ny) = (6, 5);
    let at = |i: usize, j: usize| i * ny + j;
    let corner = |i: usize, j: usize| match (i, j) {
        (0, 0) => Some([0.0, 0.0, 5.0]),
        (5, 0) => Some([22.0, -1.0, 0.0]),
        (0, 4) => Some([1.0, 16.0, 1.0]),
        (5, 4) => Some([20.0, 18.0, 6.0]),
        _ => None,
    };
    let (mut joints, mut branches, mut q) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..nx {
        for j in 0..ny {
            joints.push(match corner(i, j) {
                Some(p) => Joint::Fixed(p),
                None => Joint::Free([0.0, 30.0 * i as f64, -200.0 - 10.0 * j as f64]),
            });
            for (a, b, edge) in [(i + 1, j, j == 0 || j == 4), (i, j + 1, i == 0 || i == 5)] {
                if a < nx && b < ny {
                    branches.push([at(i, j), at(a, b)]);
                    q.push(if edge {
                        9000.0
                    } else {
                        1500.0 + 100.0 * i as f64
                    });
                }
            }
        }
    }
    (joints, branches, q)
}

#[test]
fn force_densities_by_hand_and_in_equilibrium() {
    // One joint between two supports: x = (q₁ x₁ + q₂ x₂ + p)/(q₁ + q₂).
    let joints = vec![
        Joint::Fixed([0.0, 0.0, 0.0]),
        Joint::Free([0.0, 50.0, -900.0]),
        Joint::Fixed([9.0, 0.0, 3.0]),
    ];
    let net = ForceDensityNet::new(joints, vec![[0, 1], [1, 2]]).unwrap();
    let form = net.form(&mut ReferenceBackend, &[100.0, 200.0]).unwrap();
    for (value, by_hand) in form.positions[1].into_iter().zip([6.0, 50.0 / 300.0, -1.0]) {
        close(value, by_hand, 1e-14);
    }

    let (joints, branches, q) = canopy();
    let net = ForceDensityNet::new(joints.clone(), branches.clone()).unwrap();
    let form = net.form(&mut ReferenceBackend, &q).unwrap();
    for (i, joint) in joints.iter().enumerate() {
        let Joint::Free(mut sum) = *joint else {
            continue;
        };
        for (k, &[a, b]) in branches.iter().enumerate() {
            for (from, to) in [(a, b), (b, a)] {
                if from == i {
                    for (axis, sum) in sum.iter_mut().enumerate() {
                        let d = form.positions[to][axis] - form.positions[from][axis];
                        *sum += form.forces[k] * d / form.lengths[k];
                    }
                }
            }
        }
        for value in sum {
            close(value, 0.0, 1e-9);
        }
    }
    // Densities that cancel hold nothing.
    let error = net
        .form(&mut ReferenceBackend, &vec![0.0; q.len()])
        .unwrap_err();
    assert_eq!(error.code, "ENG-E-0006");
}

#[test]
fn conditions_are_met_with_the_least_change() {
    let (joints, branches, q) = canopy();
    let net = ForceDensityNet::new(joints, branches).unwrap();
    let free = net.form(&mut ReferenceBackend, &q).unwrap();
    let ea = 4e6;
    let conditions = [
        (3, Target::Length(1.1 * free.lengths[3])),
        (10, Target::Force(1.3 * free.forces[10])),
        (
            20,
            Target::Unstressed {
                length: 0.95 * free.lengths[20],
                ea,
            },
        ),
        (31, Target::Length(0.9 * free.lengths[31])),
    ];
    let form = net
        .form_with(&mut ReferenceBackend, &q, &conditions, 1e-12, 30)
        .unwrap();
    close(form.lengths[3], 1.1 * free.lengths[3], 1e-10);
    close(form.forces[10], 1.3 * free.forces[10], 1e-7);
    close(
        form.unstressed_length(20, ea).unwrap(),
        0.95 * free.lengths[20],
        1e-10,
    );
    close(form.lengths[31], 0.9 * free.lengths[31], 1e-10);
    // A length shorter than the distance between its supports.
    let line = vec![
        Joint::Fixed([0.0; 3]),
        Joint::Free([0.0, 0.0, -10.0]),
        Joint::Fixed([4.0, 0.0, 0.0]),
    ];
    let line = ForceDensityNet::new(line, vec![[0, 1], [1, 2]]).unwrap();
    let short = [(0, Target::Length(1.0)), (1, Target::Length(1.5))];
    let result = line.form_with(&mut ReferenceBackend, &[5.0, 5.0], &short, 1e-9, 50);
    assert!(["ENG-E-0006", "ENG-E-0007"].contains(&result.unwrap_err().code));
}

/// The form, cut to its unstressed lengths, is in equilibrium as a net of cables; with constant
/// forces, dynamic relaxation finds it from a distant shape.
#[test]
fn both_methods_and_newton_agree() {
    let (joints, branches, q) = canopy();
    let net = ForceDensityNet::new(joints.clone(), branches.clone()).unwrap();
    let form = net.form(&mut ReferenceBackend, &q).unwrap();
    let flat: Vec<Node> = (joints.iter().enumerate())
        .map(|(i, joint)| match *joint {
            Joint::Fixed(p) => Node::support(p),
            Joint::Free(load) => Node {
                constant_load: load,
                ..Node::free([4.0 * (i / 5) as f64, 4.0 * (i % 5) as f64, 0.0])
            },
        })
        .collect();
    let with = |part: &dyn Fn(usize) -> Part| {
        let members = (branches.iter().enumerate()).map(|(k, b)| Member::new(*b, part(k)));
        Network::new(flat.clone(), members.collect()).unwrap()
    };
    let check = |net: &Network, free: &[f64], tolerance: f64| {
        let moved = net.displacements(free).unwrap();
        for (i, target) in form.positions.iter().enumerate() {
            for axis in 0..3 {
                let now = flat[i].position[axis] + moved[i][axis];
                close(now, target[axis], tolerance);
            }
        }
    };
    let start = vec![0.0; 26 * 3];

    let taut = with(&|k| {
        let length = form.unstressed_length(k, 3e6).unwrap();
        Part::Bar(Bar::new(length, 3e6).unwrap().acting(Acts::Tension))
    });
    let path = follow_loads(
        &taut,
        &mut ReferenceBackend,
        &start,
        &[0.0],
        &Newton::default(),
    )
    .unwrap();
    check(&taut, &path.points[0].displacements, 1e-7);
    let relaxed = Relaxation::default().run(&taut, &start, 0.0).unwrap();
    check(&taut, &relaxed.displacements, 1e-4);

    let forces = with(&|k| Part::Force(form.forces[k]));
    let relaxed = Relaxation::default().run(&forces, &start, 0.0).unwrap();
    assert!(relaxed.residual <= 1e-8 && relaxed.peaks > 0);
    // Constant forces can hold more than one shape; this one is an equilibrium.
    let near = follow_loads(
        &forces,
        &mut ReferenceBackend,
        &relaxed.displacements,
        &[0.0],
        &Newton::default(),
    );
    let near = near.unwrap();
    assert_eq!(near.points[0].negative, 0);
    for (a, b) in near.points[0]
        .displacements
        .iter()
        .zip(&relaxed.displacements)
    {
        close(*a, *b, 1e-4);
    }
}

#[test]
fn relaxation_holds_a_chain_of_catenaries() {
    // Three heavy cables end to end, thrown from a straight line above their equilibrium.
    let whole = Cable::new(66.0, 1e7, [0.0, 0.0, -80.0]).unwrap();
    let whole = whole.hang([60.0, 0.0, 6.0]).unwrap();
    let nodes = (0..4)
        .map(|i| {
            let p = [20.0 * f64::from(i), 0.0, 2.0 * f64::from(i)];
            if i % 3 == 0 {
                Node::support(p)
            } else {
                Node::free(p)
            }
        })
        .collect();
    let part = Part::Cable(Cable::new(22.0, 1e7, [0.0, 0.0, -80.0]).unwrap());
    let members = (0..3).map(|i| Member::new([i, i + 1], part)).collect();
    let net = Network::new(nodes, members).unwrap();
    let relaxed = Relaxation::default().run(&net, &[0.0; 6], 0.0).unwrap();
    for (i, moved) in net.displacements(&relaxed.displacements).unwrap()[1..3]
        .iter()
        .enumerate()
    {
        let point = whole.point((i + 1) as f64 / 3.0).unwrap().position;
        let before = net.nodes()[i + 1].position;
        let off: f64 = (0..3)
            .map(|a| (before[a] + moved[a] - point[a]).abs())
            .fold(0.0, f64::max);
        close(off, 0.0, 1e-4);
    }
    let few = Relaxation {
        max_steps: 3,
        ..Relaxation::default()
    };
    assert_eq!(
        few.run(&net, &[0.0; 6], 0.0).unwrap_err().code,
        "ENG-E-0007"
    );
}
