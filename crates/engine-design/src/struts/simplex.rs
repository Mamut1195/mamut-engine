//! Linear programming for the strength of a truss.
use super::lost;
use engine_core::{EResult, Real};

/// Below it, a coefficient of the truss counts as zero. Coefficients are of order one.
const ZERO: Real = 1e-9;

/// Largest value of the last unknown with `row · x = value` in every row and `x ≥ 0`, where
/// `caps` limits the other unknowns and `limits` some sums of them, `row · x ≤ value`. `None` if
/// nothing satisfies the rows. No coefficient or value of `limits` is negative.
///
/// Simplex in two phases.
pub(super) fn largest_last(
    rows: Vec<(Vec<Real>, Real)>,
    caps: &[Real],
    limits: Vec<(Vec<Real>, Real)>,
) -> EResult<Option<Vec<Real>>> {
    let count = caps.len();
    // Columns: unknowns, last unknown, slack of each cap and limit, artificial of each row, value.
    let artificial = 2 * count + 1 + limits.len();
    let width = artificial + rows.len() + 1;
    let (mut table, mut basis) = (Vec::new(), Vec::new());
    let mut size: Real = 0.0;
    for (index, (row, value)) in rows.iter().enumerate() {
        let sign = if *value < 0.0 { -1.0 } else { 1.0 };
        let mut line = vec![0.0; width];
        for (place, entry) in line.iter_mut().zip(row) {
            *place = sign * entry;
        }
        line[artificial + index] = 1.0;
        line[width - 1] = sign * value;
        size = size.max(value.abs());
        table.push(line);
        basis.push(artificial + index);
    }
    for (index, cap) in caps.iter().enumerate() {
        let mut line = vec![0.0; width];
        line[index] = 1.0;
        line[count + 1 + index] = 1.0;
        line[width - 1] = *cap;
        table.push(line);
        basis.push(count + 1 + index);
    }
    for (index, (row, value)) in limits.into_iter().enumerate() {
        let slack = 2 * count + 1 + index;
        let mut line = vec![0.0; width];
        line[..count].copy_from_slice(&row);
        line[slack] = 1.0;
        line[width - 1] = value;
        table.push(line);
        basis.push(slack);
    }
    let given = table.clone();
    // The columns that start as the identity end as the inverse of the basis.
    let inverse: Vec<usize> = basis.clone();
    // First phase: the artificials go to zero. Its costs are the sum of the rows.
    let mut costs = vec![0.0; width];
    for line in &table[..rows.len()] {
        for (cost, value) in costs.iter_mut().zip(line) {
            *cost += value;
        }
    }
    climb(&mut table, &mut basis, &mut costs, artificial)?;
    let left: Real = (table.iter().zip(&basis))
        .filter(|(_, &column)| column >= artificial)
        .map(|(line, _)| line[width - 1])
        .sum();
    if left > 1e-9 * size {
        return Ok(None);
    }
    // An artificial that stays, at zero, leaves for any other column. A row with none is
    // a combination of the others.
    let mut row = 0;
    while row < table.len() {
        if basis[row] >= artificial {
            let column = (0..artificial)
                .max_by(|&a, &b| table[row][a].abs().total_cmp(&table[row][b].abs()))
                .filter(|&column| table[row][column].abs() > ZERO);
            let Some(column) = column else {
                table.swap_remove(row);
                basis.swap_remove(row);
                continue;
            };
            table[row][width - 1] = 0.0;
            pivot(&mut table, &mut basis, &mut costs, row, column);
        }
        row += 1;
    }
    let mut costs = vec![0.0; width];
    costs[count] = 1.0;
    if let Some(row) = basis.iter().position(|&column| column == count) {
        for (cost, value) in costs.iter_mut().zip(&table[row]) {
            *cost -= value;
        }
    }
    climb(&mut table, &mut basis, &mut costs, artificial)?;
    let mut solution = vec![0.0; artificial];
    for (line, &column) in table.iter().zip(&basis) {
        solution[column] = line[width - 1];
    }
    // The steps add up rounding: what the given rows still miss corrects the solution.
    for _ in 0..2 {
        let missing: Vec<Real> = given
            .iter()
            .map(|row| {
                let sum: Real = row.iter().zip(&solution).map(|(a, x)| a * x).sum();
                row[width - 1] - sum
            })
            .collect();
        for (line, &column) in table.iter().zip(&basis) {
            let parts = inverse.iter().zip(&missing);
            solution[column] += parts.map(|(&place, miss)| line[place] * miss).sum::<Real>();
        }
    }
    solution.truncate(count + 1);
    for value in &mut solution {
        *value = value.max(0.0);
    }
    Ok(Some(solution))
}

/// Raises the objective until no column of the first `columns` improves it.
///
/// Many bars of a truss carry nothing, so many rows tie. The largest pivot of a tie keeps the
/// rounding small, but it can cycle: after many steps without progress the first column and the
/// first row of the tie decide, by the rule of Bland, until one makes progress.
fn climb(
    table: &mut [Vec<Real>],
    basis: &mut [usize],
    costs: &mut [Real],
    columns: usize,
) -> EResult<()> {
    let patience = table.len() + 10;
    let mut still = 0;
    for _ in 0..200 * patience {
        let mut improving = (0..columns).filter(|&column| costs[column] > ZERO);
        let first = still > patience;
        let column = if first {
            improving.next()
        } else {
            improving.max_by(|&a, &b| costs[a].total_cmp(&costs[b]))
        };
        let Some(column) = column else {
            return Ok(());
        };
        let mut leaves: Option<(usize, Real)> = None;
        for (row, line) in table.iter().enumerate() {
            if line[column] > ZERO {
                let ratio = line[line.len() - 1].max(0.0) / line[column];
                let better = leaves.is_none_or(|(other, least)| {
                    let wins = if first {
                        basis[row] < basis[other]
                    } else {
                        line[column] > table[other][column]
                    };
                    ratio < least || (ratio == least && wins)
                });
                if better {
                    leaves = Some((row, ratio));
                }
            }
        }
        // Every bar has a cap and the load needs some bar, so a row always limits the column.
        let (row, step) = leaves.ok_or_else(lost)?;
        still = if step > 0.0 { 0 } else { still + 1 };
        pivot(table, basis, costs, row, column);
    }
    Err(lost())
}

fn pivot(
    table: &mut [Vec<Real>],
    basis: &mut [usize],
    costs: &mut [Real],
    row: usize,
    column: usize,
) {
    let scale = table[row][column];
    for value in &mut table[row] {
        *value /= scale;
    }
    let line = table[row].clone();
    let others = table.iter_mut().enumerate().filter(|(i, _)| *i != row);
    for target in others.map(|(_, other)| &mut other[..]).chain([costs]) {
        let times = target[column];
        if times != 0.0 {
            for (value, pivot) in target.iter_mut().zip(&line) {
                let part = times * pivot;
                let left = *value - part;
                // What is left of two equal terms is rounding, and it would break the ties.
                *value = if left.abs() <= 1e-13 * part.abs() {
                    0.0
                } else {
                    left
                };
            }
            target[column] = 0.0;
        }
    }
    basis[row] = column;
}
