//! Forces of a slab at every place where it is compared, in every case.
use super::super::forces::row;
use super::*;
use crate::concrete_slabs::Spot;

/// Place of a slab in a case.
#[derive(Clone, Copy, Default)]
pub(super) struct Point<'a> {
    pub from: &'a str,
    pub shell: u32,
    pub position: [f64; 2],
    /// Column whose band shares the forces.
    pub column: Option<&'a str>,
}

impl Point<'_> {
    pub fn record(&self) -> Value {
        let mut record = json!({"from": self.from, "shell": self.shell, "position": self.position});
        if let Some(column) = self.column {
            record["column"] = json!(column);
        }
        record
    }
}

/// Forces per unit width at a point.
pub(super) struct Sample<'a> {
    pub point: Point<'a>,
    pub panel: &'a Panel,
    pub demand: Demand,
    /// The only direction of bars that it loads; `None` for both.
    pub only: Option<usize>,
    /// Across the first bars and normal to them, in magnitude; zero over a column, where the
    /// slab punches.
    pub shear: [f64; 2],
}

/// Largest and smallest `[Nx, Ny, Nxy, Mx, My, Mxy, Vx, Vy]`; equal without a spectrum.
type Range = [[f64; 2]; 8];

/// Calls `each` at every place and in every case.
///
/// The extremes of a spectrum do not act together: every combination of those of the moments
/// counts. The moments that some bars resist are a convex set, so those between resist too.
/// With each of them goes the largest tension of each direction, which is on the safe side.
pub(super) fn visit<'a>(
    e: &input::Execution,
    slab: &Slab,
    spots: &'a [Spot<'a>],
    names: &'a [String],
    document: &Value,
    cancel: &CancelToken,
    mut each: impl FnMut(Sample<'a>) -> Result<(), EngineError>,
) -> Result<(), Failure> {
    let count = if slab.centers { 1 } else { 5 };
    for from in names {
        cancel.check()?;
        let extremes = results(document, from)?;
        let [(first, _), rest @ ..] = extremes.as_slice() else {
            continue;
        };
        let least = rest.first().map_or(first, |(case, _)| case);
        let range = |index: usize, middle: &[f64; 3], point: usize| {
            let [Some(high), Some(low)] = [
                resultants(e, first, index, point)?,
                resultants(e, least, index, point)?,
            ] else {
                return Ok::<_, EngineError>(None);
            };
            let range = std::array::from_fn(|k| [high[k], low[k]]);
            Ok(Some(about(range, middle)))
        };
        for spot in spots {
            match spot {
                Spot::Shell(panel) => {
                    let shell = e.shells[panel.index].id;
                    for i in 0..count {
                        let Some(range) = range(panel.index, &panel.middle, i)? else {
                            break;
                        };
                        let point = Point {
                            from,
                            shell,
                            position: position(e, first, panel.index, i),
                            column: None,
                        };
                        combine(point, panel, None, &range, &mut each)?;
                    }
                }
                Spot::Band {
                    panel,
                    direction,
                    column,
                    parts,
                } => {
                    let mut mean: Range = [[0.0; 2]; 8];
                    for part in parts {
                        let own = range(part.index, &part.middle, 0)?.unwrap_or_default();
                        for (block, rows) in part.factors.iter().enumerate() {
                            for (k, row) in rows.iter().enumerate() {
                                let [high, low] = turned(row, &own[3 * block..]);
                                mean[3 * block + k][0] += part.share * high;
                                mean[3 * block + k][1] += part.share * low;
                            }
                        }
                    }
                    let point = Point {
                        from,
                        shell: e.shells[panel.index].id,
                        position: position(e, first, panel.index, 0),
                        column: Some(column),
                    };
                    combine(point, panel, Some(*direction), &mean, &mut each)?;
                }
            }
        }
    }
    Ok(())
}

/// Moves the moments from the plane of the nodes to the heights where the bars take them.
fn about(mut range: Range, middle: &[f64; 3]) -> Range {
    for (k, arm) in middle.iter().enumerate().filter(|(_, arm)| **arm != 0.0) {
        let [a, b] = range[k].map(|force| -arm * force);
        let [high, low] = range[3 + k];
        range[3 + k] = [high + a.max(b), low + a.min(b)];
    }
    range
}

/// Largest and smallest sum of some ranges with their factors.
fn turned(factors: &[f64; 3], ranges: &[[f64; 2]]) -> [f64; 2] {
    let mut sum = [0.0; 2];
    for (c, [high, low]) in factors.iter().zip(ranges) {
        let pair = if *c < 0.0 { [low, high] } else { [high, low] };
        sum = [sum[0] + c * pair[0], sum[1] + c * pair[1]];
    }
    sum
}

/// One sample for each combination of the extremes of the moments.
fn combine<'a>(
    point: Point<'a>,
    panel: &'a Panel,
    only: Option<usize>,
    range: &Range,
    each: &mut impl FnMut(Sample<'a>) -> Result<(), EngineError>,
) -> Result<(), EngineError> {
    let mut tension = [0.0_f64; 2];
    for [x, y, xy] in vertices(&range[..3]) {
        let found = panel.mesh.tension([x, y, xy])?;
        tension = [0, 1].map(|i| tension[i].max(found[i]));
    }
    let most = |k: usize| range[k][0].abs().max(range[k][1].abs());
    let shear = panel.shear([most(6), most(7)]);
    for moments in vertices(&range[3..6]) {
        each(Sample {
            point,
            panel,
            demand: Demand {
                moments: panel.moments(moments),
                tension,
            },
            only,
            shear,
        })?;
    }
    Ok(())
}

/// Every combination of the ends of three ranges, or the only one if they have no width.
fn vertices(ranges: &[[f64; 2]]) -> impl Iterator<Item = [f64; 3]> + '_ {
    let count = if ranges.iter().all(|[a, b]| a == b) {
        1
    } else {
        8
    };
    (0..count).map(|v: usize| [0, 1, 2].map(|k| ranges[k][v >> k & 1]))
}

/// Forces of a shell at one of its points, or `None` if it has no more.
fn resultants(
    e: &input::Execution,
    case: &Value,
    index: usize,
    point: usize,
) -> Result<Option<[f64; 8]>, EngineError> {
    let shell = e.shells[index].id;
    let points = row(&case["shells"], index, shell).and_then(|r| r["points"].as_array());
    let points = points.ok_or_else(|| {
        let text = format!("Shell {shell} does not exist in a stage that its design names.");
        EngineError::new("ENG-E-0010", text)
    })?;
    let read = |p: &Value| std::array::from_fn(|i| number(&p["resultants"][i]));
    Ok(points.get(point).map(read))
}

fn position(e: &input::Execution, case: &Value, index: usize, point: usize) -> [f64; 2] {
    let shell = row(&case["shells"], index, e.shells[index].id);
    let position = shell.map(|s| &s["points"][point]["position"]);
    [0, 1].map(|i| position.map_or(0.0, |p| number(&p[i])))
}
