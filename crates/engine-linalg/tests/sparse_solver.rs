//! Sparse path of the reference backend against closed-form solutions.
//!
//! Own derivations, in `provenance/ENG-LA-008-DISPERSO.md`:
//! - Chain of `n` springs `k`, fixed at one end, with a tip load `P`: `u_i = i P/k`.
//! - Same chain with equal masses `m`: `λ_j = 4 (k/m) sin²((2j−1)π / (4n+2))`.
//! - Equal floors joined by soft springs, whose modes come in groups of almost equal ones.
//! - Five-point grid `p × q` with fixed boundary:
//!   `λ_ab = 4 − 2 cos(aπ/(p+1)) − 2 cos(bπ/(q+1))`.
use engine_core::math;
use engine_linalg::{
    sturm_count, DMat, LinAlgBackend, LowestModes, ModeCount, ReferenceBackend, SparseMatrix,
    SymMatrix, Triplet,
};
use std::f64::consts::PI;

fn symmetric(n: usize, lower: &[(usize, usize, f64)]) -> SymMatrix {
    let entries: Vec<_> = lower
        .iter()
        .map(|&(row, col, value)| Triplet { row, col, value })
        .collect();
    SymMatrix::from_lower(SparseMatrix::from_triplets(n, n, &entries).unwrap()).unwrap()
}

/// `copies` separate chains of `n` unit-mass DOFs; `fixed` ties each to the ground.
fn chains(copies: usize, n: usize, k: f64, fixed: bool) -> SymMatrix {
    let mut entries = Vec::new();
    for c in 0..copies {
        for i in 0..n {
            let at = c * n + i;
            if i > 0 {
                entries.extend([(at, at, k), (at - 1, at - 1, k), (at, at - 1, -k)]);
            } else if fixed {
                entries.push((at, at, k));
            }
        }
    }
    symmetric(copies * n, &entries)
}

fn chain_eigenvalue(n: usize, k: f64, j: usize) -> f64 {
    let s = math::sin((2 * j - 1) as f64 * PI / (4 * n + 2) as f64);
    4.0 * k * s * s
}

fn diagonal(values: &[f64]) -> SymMatrix {
    let entries: Vec<_> = values.iter().enumerate().map(|(i, &v)| (i, i, v)).collect();
    symmetric(values.len(), &entries)
}

fn grid(p: usize, q: usize) -> (SymMatrix, Vec<f64>) {
    let mut entries = Vec::new();
    for a in 0..p {
        for b in 0..q {
            let at = a * q + b;
            entries.push((at, at, 4.0));
            if b > 0 {
                entries.push((at, at - 1, -1.0));
            }
            if a > 0 {
                entries.push((at, at - q, -1.0));
            }
        }
    }
    let angle = |i: usize, n: usize| 2.0 * math::cos(i as f64 * PI / (n + 1) as f64);
    let mut exact: Vec<_> = (1..=p)
        .flat_map(|a| (1..=q).map(move |b| 4.0 - angle(a, p) - angle(b, q)))
        .collect();
    exact.sort_by(f64::total_cmp);
    (symmetric(p * q, &entries), exact)
}

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance * expected.abs(),
        "{actual} != {expected}"
    );
}

/// The sparse route itself; `None` would silently exercise the dense one.
fn modes(k: &SymMatrix, m: &SymMatrix, count: usize) -> LowestModes {
    let result = ReferenceBackend
        .sparse_lowest_modes_with_check(k, m, ModeCount::Exactly(count), &mut || Ok(()))
        .unwrap()
        .expect("sparse route");
    let (n, phi) = (k.order(), result.vectors.values());
    let times = |a: &SymMatrix, col: usize| -> Vec<f64> {
        a.dense()
            .values()
            .chunks_exact(n)
            .map(|row| (0..n).map(|j| row[j] * phi[j * count + col]).sum())
            .collect()
    };
    for col in 0..count {
        let (kx, mx) = (times(k, col), times(m, col));
        let lambda = result.eigenvalues[col];
        let scale = k.dense().values().iter().fold(0.0_f64, |s, v| s.max(*v));
        for i in 0..n {
            assert!((kx[i] - lambda * mx[i]).abs() < 1e-9 * scale, "mode {col}");
        }
        for other in 0..count {
            let product: f64 = (0..n).map(|i| phi[i * count + other] * mx[i]).sum();
            let expected = if other == col { 1.0 } else { 0.0 };
            assert!(
                (product - expected).abs() < 1e-10,
                "{other}·{col}={product}"
            );
        }
    }
    result
}

#[test]
fn chain_displacements_match_the_closed_form_for_several_loads() {
    let (n, k) = (250, 8.0e6);
    let factor = ReferenceBackend.factorize(&chains(1, n, k, true)).unwrap();
    assert_eq!(factor.info().inertia, Some((n, 0, 0)));
    // Column 0: tip load. Column 1: load at DOF 99, constant beyond it.
    let mut b = vec![0.0; 2 * n];
    b[2 * (n - 1)] = 3.0e4;
    b[2 * 99 + 1] = -5.0e4;
    let u = factor.solve(&DMat::new(n, 2, b).unwrap()).unwrap();
    for i in 0..n {
        close(u.values()[2 * i], (i + 1) as f64 * 3.0e4 / k, 1e-12);
        let reached = (i + 1).min(100) as f64;
        close(u.values()[2 * i + 1], -reached * 5.0e4 / k, 1e-12);
    }
}

#[test]
fn grid_solution_and_inertia_match_the_exact_spectrum() {
    let (k, exact) = grid(13, 17);
    let n = k.order();
    let x: Vec<_> = (0..n).map(|i| (i % 7) as f64 - 2.5).collect();
    let b: Vec<_> = k
        .dense()
        .values()
        .chunks_exact(n)
        .map(|row| row.iter().zip(&x).map(|(a, x)| a * x).sum())
        .collect();
    let factor = ReferenceBackend.factorize(&k).unwrap();
    let solution = factor.solve(&DMat::new(n, 1, b).unwrap()).unwrap();
    for (actual, expected) in solution.values().iter().zip(&x) {
        close(*actual, *expected, 1e-12);
    }
    let unit = diagonal(&vec![1.0; n]);
    for below in [1, 40, 150, n - 1] {
        // A cut between two distinct eigenvalues.
        let Some(at) = (below..n).find(|&i| exact[i] - exact[i - 1] > 1e-3) else {
            continue;
        };
        let sigma = 0.5 * (exact[at - 1] + exact[at]);
        assert_eq!(
            sturm_count(&mut ReferenceBackend, &k, &unit, sigma).unwrap(),
            at
        );
    }
    let result = modes(&k, &unit, 9);
    for (actual, expected) in result.eigenvalues.iter().zip(&exact) {
        close(*actual, *expected, 1e-11);
    }
}

#[test]
fn repeated_modes_beyond_the_block_size_are_all_found() {
    // Six equal chains: every eigenvalue has multiplicity six.
    let (n, k) = (40, 1.0e5);
    let stiffness = chains(6, n, k, true);
    let mass = diagonal(&vec![1.0; 6 * n]);
    let result = modes(&stiffness, &mass, 12);
    for (i, &actual) in result.eigenvalues.iter().enumerate() {
        close(actual, chain_eigenvalue(n, k, i / 6 + 1), 1e-11);
    }
    // A request that splits a group is an error, never a silent partial answer.
    let error = ReferenceBackend
        .lowest_modes(&stiffness, &mass, 8)
        .unwrap_err();
    assert_eq!(error.code, "ENG-E-0007");
    // Unless the rest of the group is wanted: 7 and 11 are at both ends of the second one.
    for (asked, given) in [(6, 6), (7, 12), (11, 12), (13, 18)] {
        let whole = ReferenceBackend
            .sparse_lowest_modes_with_check(
                &stiffness,
                &mass,
                ModeCount::WithEquals(asked),
                &mut || Ok(()),
            )
            .unwrap()
            .expect("sparse route");
        let exact = modes(&stiffness, &mass, given);
        assert_eq!(whole.eigenvalues.len(), given);
        for (a, b) in whole.eigenvalues.iter().zip(&exact.eigenvalues) {
            close(*a, *b, 1e-11);
        }
        // Mass along the uniform direction: it does not depend on the axes of a group.
        let mass_of = |modes: &LowestModes| -> f64 {
            (0..given)
                .map(|col| {
                    let sum: f64 = (0..6 * n)
                        .map(|row| modes.vectors.values()[row * given + col])
                        .sum();
                    sum * sum
                })
                .sum()
        };
        close(mass_of(&whole), mass_of(&exact), 1e-9);
    }
}

#[test]
fn load_factors_may_end_inside_a_group_of_equal_ones() {
    // Six equal chains, in the dense route and in the sparse one. Eight factors end inside
    // the second group; forty, inside the seventh.
    for (n, count) in [(5, 8), (60, 8), (60, 40)] {
        let k = 1.0e5;
        let (stiffness, metric) = (chains(6, n, k, true), diagonal(&vec![1.0; 6 * n]));
        let result = ReferenceBackend
            .lowest_load_factors_with_check(&stiffness, &metric, count, &mut || Ok(()))
            .unwrap()
            .expect("definite stiffness");
        assert_eq!(result.eigenvalues.len(), count);
        assert_eq!(
            (result.vectors.rows(), result.vectors.cols()),
            (6 * n, count)
        );
        for (i, &actual) in result.eigenvalues.iter().enumerate() {
            close(actual, chain_eigenvalue(n, k, i / 6 + 1), 1e-11);
        }
    }
}

#[test]
fn groups_of_almost_equal_modes_are_all_found() {
    // Equal floors joined by soft springs: each mode of a floor becomes a group of as many
    // close modes as floors, `λ = μ_ab + s (2 − 2 cos(cπ/(floors+1)))`.
    let (floors, p, q, soft) = (60, 1, 4, 1e-3);
    let (floor, _) = grid(p, q);
    let size = p * q;
    let mut entries = Vec::new();
    for c in 0..floors {
        for i in 0..size {
            let at = c * size + i;
            for j in 0..=i {
                let value = floor.dense().values()[i * size + j];
                if value != 0.0 {
                    entries.push((at, c * size + j, value));
                }
            }
            entries.push((at, at, 2.0 * soft));
            if c > 0 {
                entries.push((at, at - size, -soft));
            }
        }
    }
    let wave = |a: usize, n: usize| 2.0 - 2.0 * math::cos(a as f64 * PI / (n + 1) as f64);
    let mut exact = Vec::new();
    for c in 1..=floors {
        for a in 1..=p {
            exact.extend((1..=q).map(|b| wave(a, p) + wave(b, q) + soft * wave(c, floors)));
        }
    }
    exact.sort_by(f64::total_cmp);
    let k = symmetric(floors * size, &entries);
    let m = diagonal(&vec![1.0; floors * size]);
    // Both cuts are inside the first group, of 60 modes.
    for count in [12, 17] {
        let result = modes(&k, &m, count);
        for (actual, expected) in result.eigenvalues.iter().zip(&exact) {
            close(*actual, *expected, 1e-11);
        }
    }
}

#[test]
fn massless_dofs_follow_the_others_statically() {
    // Mass only at every second DOF: two springs in series act as one of k/2.
    let (n, k) = (120, 6.0e4);
    let masses: Vec<_> = (0..2 * n).map(|i| (i % 2) as f64).collect();
    let result = modes(&chains(1, 2 * n, k, true), &diagonal(&masses), 5);
    for (i, &actual) in result.eigenvalues.iter().enumerate() {
        close(actual, chain_eigenvalue(n, k / 2.0, i + 1), 1e-11);
    }
}

#[test]
fn mechanisms_keep_their_diagnostic() {
    let free = chains(1, 150, 2.0e5, false);
    let error = ReferenceBackend.factorize(&free).err().expect("mechanism");
    assert_eq!(error.code, "ENG-E-0006");
    // A free chain has one rigid mode; the dense path reports it.
    let result = ReferenceBackend
        .lowest_modes(&free, &diagonal(&[1.0; 150]), 3)
        .unwrap();
    assert_eq!(result.rigid_mode_count, 1);
}

#[test]
fn from_lower_rejects_what_is_not_a_lower_triangle() {
    let upper = [Triplet {
        row: 0,
        col: 1,
        value: 1.0,
    }];
    for matrix in [
        SparseMatrix::from_triplets(2, 2, &upper).unwrap(),
        SparseMatrix::from_triplets(2, 3, &[]).unwrap(),
    ] {
        assert_eq!(
            SymMatrix::from_lower(matrix).unwrap_err().code,
            "ENG-E-0010"
        );
    }
}

#[test]
fn orders_beyond_the_dense_limit_are_solved_or_rejected_without_dense_storage() {
    let (p, q) = (89, 97);
    let (k, exact) = grid(p, q);
    let n = k.order();
    assert_eq!(k.try_dense().unwrap_err().code, "ENG-E-0013");
    // Five columns with different scales: a full pass of the solver plus a remainder.
    let scales = [1.0, 1e3, 1e-6, 1e9, 1e-12];
    let cols = scales.len();
    let x = |i: usize, c: usize| ((i * (c + 3)) % 11) as f64 - 5.3 * (c + 1) as f64;
    let mut b = vec![0.0; n * cols];
    for i in 0..n {
        for c in 0..cols {
            let (a, along) = (i / q, i % q);
            let mut value = 4.0 * x(i, c);
            for (inside, j) in [
                (a > 0, i.wrapping_sub(q)),
                (a + 1 < p, i + q),
                (along > 0, i.wrapping_sub(1)),
                (along + 1 < q, i + 1),
            ] {
                if inside {
                    value -= x(j, c);
                }
            }
            b[i * cols + c] = value * scales[c];
        }
    }
    let factor = ReferenceBackend.factorize(&k).unwrap();
    let solution = factor.solve(&DMat::new(n, cols, b).unwrap()).unwrap();
    for i in 0..n {
        for (c, scale) in scales.iter().enumerate() {
            let expected = x(i, c) * scale;
            close(solution.values()[i * cols + c], expected, 1e-10);
        }
    }
    let unit = diagonal(&vec![1.0; n]);
    let result = ReferenceBackend
        .sparse_lowest_modes_with_check(&k, &unit, ModeCount::Exactly(4), &mut || Ok(()))
        .unwrap()
        .expect("sparse route");
    for (actual, expected) in result.eigenvalues.iter().zip(&exact) {
        close(*actual, *expected, 1e-10);
    }
    // Without the dense fallback, a mechanism still names a DOF.
    let error = ReferenceBackend
        .factorize(&chains(1, n, 2.0e5, false))
        .err()
        .expect("mechanism");
    assert_eq!(error.code, "ENG-E-0006");
    assert_eq!(error.entities.len(), 1);
    assert_eq!(
        ReferenceBackend
            .lowest_modes(&k, &unit, 4)
            .unwrap_err()
            .code,
        "ENG-E-0013"
    );
}

#[test]
fn an_indefinite_matrix_beyond_the_dense_limit_is_unstable_and_not_unsupported() {
    // Eigenvalues 1e-8 ± 1 in the first two rows: without interchanges L grows to 1e8.
    let n = 9000;
    let mut entries: Vec<_> = (0..n)
        .map(|i| Triplet {
            row: i,
            col: i,
            value: if i < 2 { 1e-8 } else { 1.0 },
        })
        .collect();
    entries.push(Triplet {
        row: 1,
        col: 0,
        value: 1.0,
    });
    let k = SymMatrix::from_lower(SparseMatrix::from_triplets(n, n, &entries).unwrap()).unwrap();
    let error = ReferenceBackend.factorize(&k).err().unwrap();
    assert_eq!(error.code, "ENG-E-0006");
    assert!(error.message.contains("unstable"), "{error}");
}

#[test]
fn large_indefinite_matrices_keep_their_inertia_and_their_solution() {
    let (p, q) = (89, 97);
    let (k, exact) = grid(p, q);
    let n = k.order();
    let x: Vec<_> = (0..n).map(|i| (i % 7) as f64 - 2.5).collect();
    for below in [700, 2500] {
        let at = (below..n)
            .find(|&i| exact[i] - exact[i - 1] > 1e-3)
            .unwrap();
        let sigma = 0.5 * (exact[at - 1] + exact[at]);
        let lower = k.lower().unwrap();
        let mut entries = Vec::new();
        let mut b = vec![0.0; n];
        for row in 0..n {
            for at in lower.row_offsets()[row]..lower.row_offsets()[row + 1] {
                let col = lower.column_indices()[at];
                let shift = if row == col { sigma } else { 0.0 };
                let value = lower.values()[at] - shift;
                entries.push((row, col, value));
                b[row] += value * x[col];
                if row != col {
                    b[col] += value * x[row];
                }
            }
        }
        let factor = ReferenceBackend.factorize(&symmetric(n, &entries)).unwrap();
        assert_eq!(factor.info().inertia, Some((n - at, at, 0)));
        let solution = factor.solve(&DMat::new(n, 1, b).unwrap()).unwrap();
        for (actual, expected) in solution.values().iter().zip(&x) {
            close(*actual, *expected, 1e-8);
        }
    }
}
