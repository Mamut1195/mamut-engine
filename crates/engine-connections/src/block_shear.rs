//! Block shear: a part of the plate tears out with the bolts.
//!
//! Bolts stand in lines along the load. Between two lines, and between an outer line and the
//! side of the plate, there is a gap. Each gap either tears in tension, across the load at the
//! last bolts, or stays. A line with one torn gap at its side has one shear plane, from its
//! last bolt to the loaded edge; with none it has two, and that bolt line tears out alone; with
//! both it has none, and the crack crosses it. The least of all the combinations governs: the
//! usual L and U blocks, the two outer blocks of a flange, and the net section are among them.
use crate::model::{Bolt, Plate, Point, Slot};
use crate::{finite, invalid, not_negative, positive, unit};
use engine_core::math;
use engine_core::{EResult, Real};

/// Stresses that the caller takes from its code, with any factor, Pa.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TearStress {
    /// On the net area in tension. A code that reduces it for uneven tension does so here.
    pub tension: Real,
    /// On the net area in shear, at rupture.
    pub shear_net: Real,
    /// On the gross area in shear, at yield. The least of both shears counts.
    pub shear_gross: Real,
}

/// Weakest block.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockShear {
    /// Its strength, N.
    pub strength: Real,
    /// Net area in tension, m².
    pub tension_area: Real,
    /// Gross area in shear, m².
    pub shear_gross: Real,
    /// Net area in shear, m².
    pub shear_net: Real,
    /// Gaps that tear in tension, numbered from the right side of the plate looking along the
    /// load: gap 0 goes from that side to the first line of bolts.
    pub torn: Vec<usize>,
}

/// What takes material from a block: a hole, or the inner end of a weld that pulls the plate, which
/// takes none.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Opening {
    /// Center, m.
    pub at: Point,
    /// Size along the load and across it, m.
    pub size: [Real; 2],
}

impl Opening {
    /// Hole of a bolt, round or slotted, for a load along `direction`.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for a bolt, a slot, or a direction out of range.
    pub fn hole(bolt: &Bolt, slot: Option<Slot>, direction: Point) -> EResult<Self> {
        bolt.check()?;
        let [x, y] = unit(direction, "direction of the load")?;
        let size = match slot {
            None => [bolt.hole; 2],
            Some(slot) => {
                slot.check(bolt.hole)?;
                [[x, y], [-y, x]].map(|d| slot.size(bolt.hole, d))
            }
        };
        Ok(Self { at: bolt.at, size })
    }

    /// End of a weld inside the plate, where the crack starts.
    pub fn weld_end(at: Point) -> Self {
        Self { at, size: [0.0; 2] }
    }
}

/// Line of bolts along the load.
struct Line {
    /// Position to the left of the load, m.
    across: Real,
    /// Bolt farthest from the loaded edge, which is the last one of the line.
    last: Opening,
    holes: Real,
    count: Real,
}

/// Weakest block of a plate whose bolts push it along `direction`, toward the loaded edge.
///
/// `attached` are the gaps that cannot tear, because something else holds them: for a beam
/// flange, the gap with the web. The hole diameters count whole; give them with the allowance
/// of the code.
///
/// A gap whose last bolts are not side by side tears along an inclined line. Its net length
/// follows Cochrane's rule, `g + s²/(4 g)` less the holes, which came from tests.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for values out of range, bolts outside the plate, holes that
/// overlap, or a gap that does not exist.
pub fn block_shear(
    plate: &Plate,
    bolts: &[Bolt],
    direction: Point,
    stress: TearStress,
    attached: &[usize],
) -> EResult<BlockShear> {
    plate.check_holes(bolts)?;
    let openings = bolts
        .iter()
        .map(|b| Opening::hole(b, None, direction))
        .collect::<EResult<Vec<_>>>()?;
    block_shear_at(plate, &openings, direction, stress, attached)
}

/// [`block_shear`] around any holes and ends of welds. Two welds along the load tear the plate
/// between their inner ends, and shear it from there to the loaded edge.
///
/// # Errors
/// As [`block_shear`].
pub fn block_shear_at(
    plate: &Plate,
    openings: &[Opening],
    direction: Point,
    stress: TearStress,
    attached: &[usize],
) -> EResult<BlockShear> {
    if openings.is_empty() {
        return Err(invalid("Give at least one hole or end of a weld."));
    }
    for (i, opening) in openings.iter().enumerate() {
        for value in opening.at {
            finite(value, "place of a hole (m)")?;
        }
        for size in opening.size {
            not_negative(size, "size of a hole (m)")?;
        }
        if !plate.contains(opening.at) {
            return Err(invalid(format!("Hole {i} is outside the plate; move it.")));
        }
    }
    positive(stress.tension, "tension stress (Pa)")?;
    positive(stress.shear_net, "net shear stress (Pa)")?;
    positive(stress.shear_gross, "gross shear stress (Pa)")?;
    let along = unit(direction, "direction of the load")?;
    let left = [-along[1], along[0]];
    let lines = lines(openings, along);
    if let Some(gap) = attached.iter().find(|g| **g > lines.len()) {
        return Err(invalid(format!(
            "Gap {gap} does not exist: the plate has gaps 0 to {}.",
            lines.len()
        )));
    }
    let tears: Vec<Real> = gaps(plate, &lines, along, left)?;
    // Gross and net length of one shear plane of each line.
    let shears: Vec<[Real; 2]> = lines
        .iter()
        .map(|line| {
            let gross = plate.edge_distance(line.last.at, along);
            [gross, gross - (line.count - 0.5) * line.holes / line.count]
        })
        .collect();
    if shears.iter().any(|s| s[1] <= 0.0) {
        return Err(invalid(
            "The holes of a line overlap or pass the edge; separate them.",
        ));
    }
    // A gap that stays costs one shear plane at each of its lines, whatever the others do: so
    // each gap chooses alone, once with the gross shear and once with the net one.
    let choose = |shear: Real, kind: usize| {
        let mut cost = 0.0;
        let mut torn = Vec::new();
        for (gap, tear) in tears.iter().enumerate() {
            let sides = [gap.checked_sub(1), Some(gap)];
            let planes = sides.into_iter().flatten().filter_map(|i| shears.get(i));
            let whole = shear * planes.map(|s| s[kind]).sum::<Real>();
            let open = stress.tension * tear;
            if open < whole && !attached.contains(&gap) {
                cost += open;
                torn.push(gap);
            } else {
                cost += whole;
            }
        }
        (cost, torn)
    };
    let (gross, net) = (choose(stress.shear_gross, 0), choose(stress.shear_net, 1));
    let torn = if gross.0 <= net.0 { gross.1 } else { net.1 };
    let t = plate.thickness();
    let mut areas = [0.0; 3];
    for gap in &torn {
        areas[0] += t * tears[*gap];
    }
    for (i, [gross, net]) in shears.iter().enumerate() {
        let planes = 2 - torn.iter().filter(|g| **g == i || **g == i + 1).count();
        areas[1] += t * planes as Real * gross;
        areas[2] += t * planes as Real * net;
    }
    let [tension_area, shear_gross, shear_net] = areas;
    Ok(BlockShear {
        strength: stress.tension * tension_area
            + (stress.shear_gross * shear_gross).min(stress.shear_net * shear_net),
        tension_area,
        shear_gross,
        shear_net,
        torn,
    })
}

/// Lines of bolts from right to left of the load.
fn lines(openings: &[Opening], along: Point) -> Vec<Line> {
    let place = |p: Point| {
        [
            p[0] * along[0] + p[1] * along[1],
            p[1] * along[0] - p[0] * along[1],
        ]
    };
    let mut sorted: Vec<_> = openings.iter().map(|b| (place(b.at), *b)).collect();
    sorted.sort_by(|a, b| a.0[1].total_cmp(&b.0[1]).then(a.0[0].total_cmp(&b.0[0])));
    let mut lines: Vec<Line> = Vec::new();
    for ([_, across], bolt) in sorted {
        match lines.last_mut() {
            // Bolts within a tenth of a hole are in the same line.
            Some(line) if across - line.across < (0.1 * bolt.size[1]).max(1e-9) => {
                if place(bolt.at)[0] < place(line.last.at)[0] {
                    line.last = bolt;
                }
                line.holes += bolt.size[0];
                line.count += 1.0;
            }
            _ => lines.push(Line {
                across,
                last: bolt,
                holes: bolt.size[0],
                count: 1.0,
            }),
        }
    }
    lines
}

/// Net length of each gap.
fn gaps(plate: &Plate, lines: &[Line], along: Point, left: Point) -> EResult<Vec<Real>> {
    let side =
        |line: &Line, to: Point| plate.edge_distance(line.last.at, to) - line.last.size[1] / 2.0;
    let mut net = vec![side(&lines[0], [-left[0], -left[1]])];
    for pair in lines.windows(2) {
        let (a, b) = (&pair[0].last, &pair[1].last);
        let [dx, dy] = [0, 1].map(|i| b.at[i] - a.at[i]);
        let gage = dx * left[0] + dy * left[1];
        let stagger = dx * along[0] + dy * along[1];
        // Past s = 2 g, Cochrane's line is longer than the straight one between the bolts.
        let length = (gage + stagger * stagger / (4.0 * gage)).min(math::hypot(dx, dy));
        net.push(length - (a.size[1] + b.size[1]) / 2.0);
    }
    net.push(side(&lines[lines.len() - 1], left));
    if net.iter().any(|n| *n <= 0.0) {
        return Err(invalid(
            "Two holes overlap, or one passes the edge; move them apart.",
        ));
    }
    Ok(net)
}
