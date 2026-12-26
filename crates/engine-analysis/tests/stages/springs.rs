//! Second order of springs with a length, by hand.
use super::*;
use engine_core::math;
use engine_elements_spring::{LinearSpring, SpringAxes, SpringConnection};

fn spring(f: &mut Frame, nodes: &[u32], k: f64, axes: SpringAxes, dof: Dof) {
    let connection = if nodes.len() == 1 {
        SpringConnection::Ground
    } else {
        SpringConnection::BetweenNodes
    };
    let body = LinearSpring::new(Dim::D2, connection, k, &[dof], axes).unwrap();
    let id = MemberId(f.members.len() as u32 + 1);
    let nodes = nodes.iter().map(|n| NodeId(*n)).collect();
    f.members.push((id, nodes, Box::new(body), None));
    f.loads.push(vec![vec![]; f.model.cases.len()]);
}

fn once(f: &Frame, loads: Vec<StageLoad>) -> Stage {
    Stage {
        id: "all".into(),
        add: f.whole(),
        loads,
        ..Stage::default()
    }
}

/// A strut on the ground from `foot`, whose head is at the origin on two springs of the axes.
fn strut(foot: [f64; 2], axes: SpringAxes, [k, x, y]: [f64; 3]) -> Frame {
    let mut f = Frame::new(&[foot, [0.0, 0.0]], &["q"]);
    f.second_order = true;
    f.support("a", 1, &[Dof::Ux, Dof::Uy]);
    spring(&mut f, &[1, 2], k, axes, Dof::Ux);
    spring(&mut f, &[2], x, SpringAxes::Global, Dof::Ux);
    spring(&mut f, &[2], y, SpringAxes::Global, Dof::Uy);
    f
}

#[test]
fn a_strut_pushes_its_head_aside_and_a_tie_holds_it() {
    // Vertical: u = H / (kx + N/L), with N = −P k / (k + ky), and it falls when kx L = −N.
    let (l, [k, x, y]) = (2.5, [8e6, 3e5, 2e6]);
    let up = SpringAxes::Direction([0.0, 1.0, 0.0]);
    let critical = x * l * (k + y) / k;
    for share in [0.8, -1.7] {
        let mut f = strut([0.0, -l], up, [k, x, y]);
        f.nodal(0, 2, Dof::Ux, 700.0);
        f.nodal(0, 2, Dof::Uy, -share * critical);
        let stage = once(&f, vec![load(0, 1.0, false)]);
        let case = &f.run(std::slice::from_ref(&stage), 1)[0];
        let side = 700.0 / (x * (1.0 - share));
        close(moved(case, 2)[0], side, 1e-9);
        // The foot takes the axial force at the moved head.
        let foot = case.nodes[0].reactions;
        close(foot[0], share * x * side, 1e-9);
        let axial = share * x * l;
        close(foot[1], axial, 1e-9);
        close(foot[1] * side, foot[0] * l, 1e-9);
    }
    for (share, stands) in [(0.999, true), (1.001, false)] {
        let mut f = strut([0.0, -l], up, [k, x, y]);
        f.nodal(0, 2, Dof::Uy, -share * critical);
        let found = f.run_with(&[once(&f, vec![load(0, 1.0, false)])], 1, &[], |_| ());
        match found {
            Ok(()) => assert!(stands),
            Err(e) => assert!(!stands && e.code == "ENG-E-0006", "{}", e.message),
        }
    }
}

#[test]
fn an_inclined_spring_balances_where_its_head_goes() {
    // Its axis along the line, and turned from it: then only the part along the line turns.
    let foot = [-3.0, 1.0];
    let length = math::sqrt(10.0);
    let line = [3.0 / length, -1.0 / length];
    let [k, x, y] = [5e6, 4e5, 9e5];
    for axis in [line, [1.0, 0.0], [0.6, 0.8]] {
        let axes = SpringAxes::Direction([axis[0], axis[1], 0.0]);
        let mut f = strut(foot, axes, [k, x, y]);
        let push = [-6e5, 3e5];
        f.nodal(0, 2, Dof::Ux, push[0]);
        f.nodal(0, 2, Dof::Uy, push[1]);
        let case = &f.run(&[once(&f, vec![load(0, 1.0, false)])], 1)[0];
        let u = moved(case, 2);
        let own = k * (axis[0] * u[0] + axis[1] * u[1]);
        let tension = own * (axis[0] * line[0] + axis[1] * line[1]);
        let along = u[0] * line[0] + u[1] * line[1];
        assert!(tension < -1e5);
        for (i, soft) in [x, y].into_iter().enumerate() {
            let across = (u[i] - along * line[i]) / length;
            close(
                own * axis[i] + tension * across + soft * u[i],
                push[i],
                1e-9,
            );
            assert!((tension * across).abs() > 1e-3 * push[i].abs());
        }
    }
}

#[test]
fn springs_without_length_or_that_turn_add_nothing() {
    let mut whole = vec![];
    for second_order in [false, true] {
        let mut f = Frame::new(&[[0.0, 0.0], [0.0, 0.0], [0.0, -2.0]], &["q"]);
        f.second_order = second_order;
        f.support("a", 1, &HOLD);
        f.support("b", 3, &HOLD);
        for dof in HOLD {
            spring(&mut f, &[1, 2], 1e6, SpringAxes::Global, dof);
        }
        spring(&mut f, &[3, 2], 4e6, SpringAxes::Global, Dof::Rz);
        for (dof, value) in HOLD.into_iter().zip([3e3, -9e6, 2e3]) {
            f.nodal(0, 2, dof, value);
        }
        whole.push(f.run(&[once(&f, vec![load(0, 1.0, false)])], 1));
    }
    for (a, b) in whole[0][0].nodes.iter().zip(&whole[1][0].nodes) {
        for i in 0..6 {
            close(a.displacements[i], b.displacements[i], 1e-12);
        }
    }
}
