//! `model.rigid_links`: nodes that follow a master with a rigid piece; see
//! `provenance/ENG-ASM-002.md`. The arms of a member, `offset_i` and `offset_j`, are the same
//! mechanics written inside the element, so they are the comparison here.
use engine_api::{Results, Structure};
use engine_core::Dof;
use serde_json::json;

const ALL: [Dof; 6] = [Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx, Dof::Ry, Dof::Rz];

#[track_caller]
fn close(a: &[f64], b: &[f64], tolerance: f64) {
    let size = b.iter().fold(1e-300_f64, |m, v| m.max(v.abs()));
    for (x, y) in a.iter().zip(b) {
        assert!((x - y).abs() <= tolerance * size, "{a:?} is not {b:?}");
    }
}

fn frame() -> Structure {
    let mut s = Structure::space();
    s.material("steel", &[("E", 200e9), ("G", 77e9), ("rho", 7850.0)]);
    s.section(
        "column",
        &[("A", 0.01), ("J", 1e-6), ("Iy", 4e-5), ("Iz", 9e-5)],
    );
    s.section(
        "beam",
        &[("A", 0.008), ("J", 1e-6), ("Iy", 2e-5), ("Iz", 7e-5)],
    );
    s.allow_experimental();
    s
}

/// Portal whose beam hangs 0.4 m below the tops of its columns, and 0.2 m to one side, with a
/// heavy load on them. With links, the beam has nodes of its own.
fn portal(links: bool) -> Structure {
    let mut s = frame();
    s.node(1, [0.0; 3]).node(2, [6.0, 0.0, 0.0]);
    s.node(3, [0.0, 0.0, 4.0]).node(4, [6.0, 0.0, 4.0]);
    s.fixed(1).fixed(2);
    // The left column ends 0.5 m below its top.
    let end = [0.0, 0.0, -0.5];
    let arm = [0.0, 0.2, -0.4];
    if links {
        s.node(5, [0.0, 0.2, 3.6]).node(6, [6.0, 0.2, 3.6]);
        s.node(7, [0.0, 0.0, 3.5]);
        s.member(1, [1, 7], "column", "steel");
        s.member(2, [2, 4], "column", "steel");
        s.member(3, [5, 6], "beam", "steel");
        s.rigid_link(3, &[5, 7], &[]).rigid_link(4, &[6], &ALL);
    } else {
        s.member(1, [1, 3], "column", "steel")
            .offsets([0.0; 3], end);
        s.member(2, [2, 4], "column", "steel");
        s.member(3, [3, 4], "beam", "steel").offsets(arm, arm);
    }
    for node in [3, 4] {
        s.node_load("gravity", node, [0.0, 0.0, -6e5, 0.0, 0.0, 0.0]);
    }
    s.uniform_load("gravity", 3, [0.0, 0.0, -2e4]);
    s.node_load("wind", 3, [2e4, 5e3, 0.0, 0.0, 0.0, 0.0]);
    s
}

fn compare(linked: &Results, whole: &Results, find: impl Fn(&Results) -> Vec<[f64; 6]>) {
    for (a, b) in find(linked).iter().zip(find(whole)) {
        close(&a[..3], &b[..3], 1e-8);
        close(&a[3..], &b[3..], 1e-8);
    }
}

#[test]
fn a_link_is_the_arm_of_a_member() {
    let [linked, whole] = [true, false].map(portal);
    let all = |r: &Results, name: &str| {
        let case = r.case(name).unwrap();
        let mut found = Vec::new();
        for id in 1..=4 {
            let node = case.node(id).unwrap();
            found.extend([node.displacements, node.reactions]);
        }
        found
    };
    let statics = [&linked, &whole].map(|s| s.static_linear().unwrap());
    for name in ["gravity", "wind"] {
        compare(&statics[0], &statics[1], |r| all(r, name));
    }
    // The slaves move with their master.
    let case = statics[0].case("wind").unwrap();
    let [master, slave] = [3, 5].map(|id| case.node(id).unwrap().displacements);
    let (r, [rx, ry, rz]) = ([0.0, 0.2, -0.4], [master[3], master[4], master[5]]);
    let turned = [
        ry * r[2] - rz * r[1],
        rz * r[0] - rx * r[2],
        rx * r[1] - ry * r[0],
    ];
    let expected: Vec<_> = (0..3).map(|k| master[k] + turned[k]).collect();
    close(&slave[..3], &expected, 1e-12);
    close(&slave[3..], &master[3..], 1e-12);
}

/// Portal in the plane whose left column ends 0.5 m below its top, and whose beam joins both
/// 0.4 m below and 0.3 m inside.
fn flat(links: bool) -> Structure {
    let mut s = Structure::plane();
    s.material("steel", &[("E", 200e9)]);
    s.section("column", &[("A", 0.01), ("I", 9e-5)]);
    s.section("beam", &[("A", 0.008), ("I", 7e-5)]);
    s.node(1, [0.0; 3]).node(2, [6.0, 0.0, 0.0]);
    s.node(3, [0.0, 4.0, 0.0]).node(4, [6.0, 4.0, 0.0]);
    s.fixed(1).fixed(2);
    if links {
        s.node(5, [0.3, 3.6, 0.0]).node(6, [5.7, 3.6, 0.0]);
        s.node(7, [0.0, 3.5, 0.0]);
        s.member(1, [1, 7], "column", "steel");
        s.member(3, [5, 6], "beam", "steel");
        s.rigid_link(3, &[5, 7], &[]).rigid_link(4, &[6], &[]);
    } else {
        s.member(1, [1, 3], "column", "steel")
            .offsets([0.0; 3], [0.0, -0.5, 0.0]);
        s.member(3, [3, 4], "beam", "steel")
            .offsets([0.3, -0.4, 0.0], [-0.3, -0.4, 0.0]);
    }
    s.member(2, [2, 4], "column", "steel");
    for node in [3, 4] {
        s.node_load("gravity", node, [0.0, -6e5, 0.0, 0.0, 0.0, 0.0]);
    }
    s.uniform_load("gravity", 3, [0.0, -2e4, 0.0]);
    s.node_load("wind", 3, [2e4, 0.0, 0.0, 0.0, 0.0, 0.0]);
    s.allow_experimental();
    s
}

#[test]
fn the_arms_of_the_links_turn_in_second_order() {
    let both = [true, false].map(flat);
    let second = both
        .each_ref()
        .map(|s| s.p_delta(("gravity", 1.0), ("wind", 1.0)).unwrap());
    compare(&second[0], &second[1], |r| {
        let total = r.combination("pDelta").unwrap();
        let nodes = (1..=4).map(|id| total.node(id).unwrap());
        nodes.flat_map(|n| [n.displacements, n.reactions]).collect()
    });
    let factors = both.each_ref().map(|s| {
        let found = s.buckling(("gravity", 1.0), 2).unwrap();
        let modes = found.buckling_modes().iter();
        modes.map(|m| m.factor).collect::<Vec<_>>()
    });
    close(&factors[0], &factors[1], 1e-8);
}

#[test]
fn modes_and_stories_see_the_links() {
    let build = |links| {
        let mut s = portal(links);
        s.mass(3, [2e4, 2e4, 2e4, 0.0, 0.0, 0.0]);
        s.mass(4, [2e4, 2e4, 2e4, 0.0, 0.0, 0.0]);
        s.story("one", 0.0, 4.0);
        s
    };
    let [linked, whole] = [true, false].map(build);
    let options = json!({"mode_count": 3, "mass_kind": "lumped", "directions": [[1, 0, 0]]});
    let modal = json!({"method": "modal", "options": options});
    let periods = [&linked, &whole].map(|s| {
        let found = s.run(modal.clone()).unwrap();
        found
            .modes
            .iter()
            .map(|m| m.period.unwrap())
            .collect::<Vec<_>>()
    });
    close(&periods[0], &periods[1], 1e-9);
    // The left column reaches the upper level through a link.
    let found = [&linked, &whole].map(|s| s.static_linear().unwrap());
    let [a, b] = [&found[0], &found[1]].map(|r| r.case("wind").unwrap().story("one").unwrap());
    close(&a.bottom, &b.bottom, 1e-8);
    close(&a.top[..3], &b.top[..3], 1e-8);
    close(&a.top[..2], &[2e4, 5e3], 1e-8);
}

#[test]
fn links_go_on_from_floors_and_other_links() {
    // Four columns under a rigid floor. A post hangs from one of its nodes, and an arm from the
    // post; the load at its end is the same load on the node with its moment.
    let build = |links: bool| {
        let mut s = frame();
        for (i, [x, y]) in [[0.0, 0.0], [6.0, 0.0], [6.0, 5.0], [0.0, 5.0]]
            .iter()
            .enumerate()
        {
            let i = i as u32;
            s.node(i + 1, [*x, *y, 0.0]).node(i + 11, [*x, *y, 3.0]);
            s.member(i + 1, [i + 1, i + 11], "column", "steel");
            s.fixed(i + 1);
        }
        s.diaphragm(11, &[12, 13, 14]);
        let force = [3e3, -2e3, -5e3];
        if links {
            s.node(30, [6.0, 5.0, 3.8]).node(31, [7.1, 5.4, 3.8]);
            s.rigid_link(13, &[30], &ALL).rigid_link(30, &[31], &ALL);
            s.node_load("load", 31, [force[0], force[1], force[2], 0.0, 0.0, 0.0]);
        } else {
            let (r, f) = ([1.1, 0.4, 0.8], force);
            let moment = [
                r[1] * f[2] - r[2] * f[1],
                r[2] * f[0] - r[0] * f[2],
                r[0] * f[1] - r[1] * f[0],
            ];
            let [mx, my, mz] = moment;
            s.node_load("load", 13, [f[0], f[1], f[2], mx, my, mz]);
        }
        s
    };
    let found = [true, false].map(|links| build(links).static_linear().unwrap());
    let read = |r: &Results| {
        let case = r.case("load").unwrap();
        let ids = [1, 2, 3, 4, 11, 12, 13];
        let nodes = ids.map(|id| case.node(id).unwrap().clone());
        nodes.map(|n| [n.displacements, n.reactions]).concat()
    };
    compare(&found[0], &found[1], read);
}

#[test]
fn a_component_that_is_left_out_stays_free() {
    // Cantilever joined to a post by a pin: the pin takes no moment.
    let mut s = Structure::plane();
    s.material("steel", &[("E", 200e9)]);
    s.section("b", &[("A", 1.0), ("I", 1e-4)]);
    s.node(1, [0.0; 3]).node(2, [3.0, 0.0, 0.0]);
    s.node(3, [3.0, 0.0, 0.0]).node(4, [5.0, 0.0, 0.0]);
    s.member(1, [1, 2], "b", "steel");
    s.member(2, [3, 4], "b", "steel");
    s.fixed(1).fixed(4);
    s.rigid_link(2, &[3], &[Dof::Ux, Dof::Uy]);
    s.node_load("p", 2, [0.0, -1e4, 0.0, 0.0, 0.0, 0.0]);
    let found = s.static_linear().unwrap();
    let case = found.case("p").unwrap();
    // Two cantilevers share the load: k = 3 E I / L³.
    let k = [3.0_f64, 2.0].map(|l| 3.0 * 200e9 * 1e-4 / (l * l * l));
    let down = -1e4 / (k[0] + k[1]);
    close(
        &[case.node(2).unwrap().uy(), case.node(3).unwrap().uy()],
        &[down; 2],
        1e-9,
    );
    let shares = [1, 4].map(|id| case.node(id).unwrap().reactions[1]);
    close(&shares, &k.map(|k| -k * down), 1e-9);
}

#[test]
fn mistakes_say_what_to_change() {
    let refused = |change: &dyn Fn(&mut Structure), text: &str| {
        let mut s = portal(true);
        change(&mut s);
        let message = s.static_linear().unwrap_err().to_string();
        assert!(message.contains(text), "{message}");
    };
    refused(
        &|s| _ = s.rigid_link(4, &[5], &[]),
        "already follows another",
    );
    refused(&|s| _ = s.rigid_link(5, &[3], &[]), "go around");
    refused(
        &|s| _ = s.support(6, &[Dof::Uz]),
        "cannot follow a rigid link",
    );
    refused(&|s| _ = s.rigid_link(3, &[3], &[]), "different nodes");
    refused(
        &|s| _ = s.rigid_link(3, &[99], &ALL),
        "rigid link does not exist",
    );
}

/// A floor that deforms in its plane needs nothing new: a membrane does it. Two lines of
/// frames, as springs, joined by a deck that works in shear.
#[test]
fn a_membrane_is_a_semi_rigid_floor() {
    let (span, width) = (8.0, 10.0);
    let lines = [(4e7, 3e4), (1e7, 9e4)];
    let deck = |thickness: f64| {
        let mut s = frame();
        s.material("deck", &[("E", 24e9), ("G", 1e10)]);
        for (i, (stiffness, load)) in (0..2_u32).zip(lines) {
            for j in 0..2_u32 {
                let id = 1 + i + 2 * j;
                s.node(id, [f64::from(i) * span, f64::from(j) * width, 0.0]);
                s.support(id, &[Dof::Ux, Dof::Uz, Dof::Rx, Dof::Ry]);
                s.spring(10 + id, &[id], Dof::Uy, stiffness / 2.0);
                s.node_load("wind", id, [0.0, load / 2.0, 0.0, 0.0, 0.0, 0.0]);
            }
        }
        s.shell(1, [1, 2, 4, 3], thickness, "deck", None);
        let found = s.static_linear().unwrap();
        let case = found.case("wind").unwrap();
        [1, 2].map(|id| case.node(id).unwrap().displacements[1])
    };
    // From each line on its own to a rigid floor.
    for thickness in [1e-5, 1e-3, 1.0] {
        let shear = 1e10 * thickness * width / span;
        let [(k1, p1), (k2, p2)] = lines;
        let (a, b) = (k1 + shear, k2 + shear);
        let det = a * b - shear * shear;
        let expected = [(p1 * b + p2 * shear) / det, (p2 * a + p1 * shear) / det];
        close(&deck(thickness), &expected, 1e-9);
    }
}
