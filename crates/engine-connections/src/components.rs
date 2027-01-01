//! Component method: a joint as springs in series and in parallel.
//!
//! Each component of a joint, such as a column flange in bending or a bolt in tension, is a
//! [`Law`] of force against deformation. Components of one row act in series, and those side by
//! side in parallel. [`Joint`] puts rows at their heights between two rigid faces and gives the
//! rotation, moment, and stiffness with any axial force. Stiffnesses and strengths of the
//! components come from the caller.
//!
//! ```
//! use engine_connections::components::{Joint, Law, Row, Side};
//! let flange = Law::elastic_plastic(4e8, 200e3, None)?;
//! let bolts = Law::elastic_plastic(12e8, 300e3, Some(0.004))?;
//! let tension = Law::series(&[flange, bolts])?;
//! assert!((tension.stiffness() - 3e8).abs() < 1.0);
//! let joint = Joint::new(vec![
//!     Row { height: 0.3, side: Side::Tension, law: tension },
//!     Row { height: 0.0, side: Side::Compression, law: Law::elastic_plastic(6e8, 500e3, None)? },
//! ])?;
//! // z² / (1/k₁ + 1/k₂)
//! assert!((joint.initial_stiffness()? - 0.09 * 2e8).abs() < 1.0);
//! assert!((joint.moment_strength(0.0)? - 200e3 * 0.3).abs() < 1e-6);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use crate::{finite, invalid, not_negative, positive};
use engine_core::{EResult, Real};

/// Force against deformation of a component: straight lines from the origin, whose force does
/// not decrease, and constant after the last one.
#[derive(Clone, Debug, PartialEq)]
pub struct Law {
    /// `[deformation, force]`, from the origin; the force grows from each point to the next.
    line: Vec<[Real; 2]>,
    /// Deformation at which it breaks, m; without it, it yields forever.
    capacity: Option<Real>,
}

impl Law {
    /// Elastic with a `stiffness`, N/m, up to a `strength`, N, and then plastic up to a
    /// deformation `capacity`, m. A brittle component has its capacity at the end of the
    /// elastic part.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values that are not positive or a capacity below the
    /// elastic deformation.
    pub fn elastic_plastic(
        stiffness: Real,
        strength: Real,
        capacity: Option<Real>,
    ) -> EResult<Self> {
        positive(stiffness, "stiffness of the component (N/m)")?;
        positive(strength, "strength of the component (N)")?;
        Self::points(&[[strength / stiffness, strength]], capacity)
    }

    /// Lines through some `[deformation, force]` points, in m and N.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` without points, when deformation or force does not
    /// increase, or for a capacity below the last deformation.
    pub fn points(points: &[[Real; 2]], capacity: Option<Real>) -> EResult<Self> {
        let mut line = vec![[0.0, 0.0]];
        for [deformation, force] in points {
            finite(*deformation, "deformation (m)")?;
            finite(*force, "force (N)")?;
            let last = line[line.len() - 1];
            if *deformation <= last[0] || *force <= last[1] {
                return Err(invalid(
                    "Deformations and forces of a component must increase from zero.",
                ));
            }
            line.push([*deformation, *force]);
        }
        if line.len() < 2 {
            return Err(invalid("A component needs at least one point."));
        }
        if let Some(capacity) = capacity {
            let elastic = line[line.len() - 1][0];
            if finite(capacity, "deformation capacity (m)")? < elastic * (1.0 - 1e-12) {
                return Err(invalid(format!(
                    "The deformation capacity must be at least {elastic} m, where the law ends."
                )));
            }
        }
        Ok(Self { line, capacity })
    }

    /// Initial stiffness, N/m.
    pub fn stiffness(&self) -> Real {
        self.line[1][1] / self.line[1][0]
    }

    /// Largest force, N.
    pub fn strength(&self) -> Real {
        self.end()[1]
    }

    /// Deformation at which it breaks, m.
    pub fn capacity(&self) -> Option<Real> {
        self.capacity
    }

    /// Force at a deformation, N; zero below zero. It does not look at the capacity.
    pub fn force(&self, deformation: Real) -> Real {
        if deformation <= 0.0 {
            return 0.0;
        }
        match self.line.windows(2).find(|w| deformation <= w[1][0]) {
            Some(w) => {
                let ([x0, y0], [x1, y1]) = (w[0], w[1]);
                y0 + (y1 - y0) * (deformation - x0) / (x1 - x0)
            }
            None => self.strength(),
        }
    }

    /// Least deformation with a force that it reaches.
    fn deformation(&self, force: Real) -> Real {
        match self.line.windows(2).find(|w| force <= w[1][1]) {
            Some(w) => {
                let ([x0, y0], [x1, y1]) = (w[0], w[1]);
                x0 + (x1 - x0) * (force - y0) / (y1 - y0)
            }
            None => self.end()[0],
        }
    }

    /// The same law up to a smaller strength, N, where it yields.
    pub fn capped(&self, strength: Real) -> Self {
        if strength >= self.strength() {
            return self.clone();
        }
        let mut line = vec![[0.0, 0.0]];
        if strength > 0.0 {
            let below = self.line[1..].iter().take_while(|p| p[1] < strength);
            line.extend(below);
            line.push([self.deformation(strength), strength]);
        } else {
            line.push([self.line[1][0], 0.0]);
        }
        Self {
            line,
            capacity: self.capacity,
        }
    }

    fn end(&self) -> [Real; 2] {
        self.line[self.line.len() - 1]
    }

    /// Components one after the other: the same force, and the sum of deformations. The weakest
    /// gives the strength, and only those as weak as it yield.
    ///
    /// # Errors
    /// `ENG-E-0010` for no components.
    pub fn series(laws: &[Self]) -> EResult<Self> {
        let strength = laws
            .iter()
            .map(Self::strength)
            .fold(Real::INFINITY, Real::min);
        let forces = laws.iter().flat_map(|l| l.line.iter().map(|p| p[1]));
        let forces = sorted(forces.filter(|f| *f <= strength));
        let total = |force: Real| laws.iter().map(|l| l.deformation(force)).sum::<Real>();
        let line: Vec<_> = forces.into_iter().map(|f| [total(f), f]).collect();
        let last = laws.iter().map(|l| {
            if l.strength() == strength {
                l.capacity
            } else {
                Some(l.deformation(strength))
            }
        });
        Self::joined(line, last.sum())
    }

    /// Components side by side: the same deformation, and the sum of forces. The first that
    /// breaks ends the law.
    ///
    /// # Errors
    /// `ENG-E-0010` for no components.
    pub fn parallel(laws: &[Self]) -> EResult<Self> {
        let first = laws.iter().filter_map(|l| l.capacity);
        let first = first.fold(None, |m: Option<Real>, c| Some(m.map_or(c, |m| m.min(c))));
        let ends = laws.iter().flat_map(|l| l.line.iter().map(|p| p[0]));
        let limit = first.unwrap_or(Real::INFINITY);
        let ends = sorted(ends.chain(first).filter(|d| *d <= limit));
        let total = |d: Real| laws.iter().map(|l| l.force(d)).sum::<Real>();
        let mut line: Vec<[Real; 2]> = Vec::new();
        for d in ends {
            let force = total(d);
            if line.last().is_none_or(|p| force > p[1]) {
                line.push([d, force]);
            }
        }
        Self::joined(line, first)
    }

    fn joined(line: Vec<[Real; 2]>, capacity: Option<Real>) -> EResult<Self> {
        if line.len() < 2 {
            return Err(invalid("Give at least one component."));
        }
        Ok(Self { line, capacity })
    }
}

/// Values in increasing order, without those that only differ by rounding.
fn sorted(values: impl Iterator<Item = Real>) -> Vec<Real> {
    let mut all: Vec<Real> = values.collect();
    all.sort_by(Real::total_cmp);
    // The larger of two equal values stays, so that the last one is the exact end.
    let mut kept: Vec<Real> = Vec::with_capacity(all.len());
    for value in all {
        match kept.last_mut() {
            Some(last) if *last > 0.0 && value - *last <= 1e-12 * value => *last = value,
            Some(last) if *last == value => {}
            _ => kept.push(value),
        }
    }
    kept
}

/// Direction in which a row works.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// It resists when the faces separate, as bolts do.
    Tension,
    /// It resists when they close, as a flange against a column.
    Compression,
}

/// Components at one height of a joint.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Height from the axis of the member, m.
    pub height: Real,
    /// Direction in which it works.
    pub side: Side,
    /// Law of the whole row.
    pub law: Law,
}

/// Rows between two rigid faces.
#[derive(Clone, Debug, PartialEq)]
pub struct Joint {
    rows: Vec<Row>,
}

/// State of a joint at a rotation.
#[derive(Clone, Debug, PartialEq)]
pub struct JointState {
    /// Moment about the axis of the member, N·m; positive pulls the rows above.
    pub moment: Real,
    /// Separation of the faces at the axis, m.
    pub opening: Real,
    /// Force of each row, N, in order; tension positive.
    pub forces: Vec<Real>,
    /// Rows past their deformation capacity. Their forces still count in the moment, so a
    /// state with any row here is not valid.
    pub broken: Vec<usize>,
}

impl Joint {
    /// Joint from its rows, in any order.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for no rows or a height that is not finite.
    pub fn new(rows: Vec<Row>) -> EResult<Self> {
        if rows.is_empty() {
            return Err(invalid("A joint needs at least one row."));
        }
        for row in &rows {
            finite(row.height, "height of a row (m)")?;
        }
        Ok(Self { rows })
    }

    /// Joint whose groups of rows limit their strengths, as [`limit_rows`] does from the highest
    /// row down. A row with nothing left takes no force.
    ///
    /// # Errors
    /// As [`Self::new`] and [`limit_rows`].
    pub fn with_groups(mut rows: Vec<Row>, groups: &[RowGroup]) -> EResult<Self> {
        for row in &rows {
            finite(row.height, "height of a row (m)")?;
        }
        let mut order: Vec<usize> = (0..rows.len()).collect();
        order.sort_by(|a, b| rows[*b].height.total_cmp(&rows[*a].height));
        let alone: Vec<Real> = order.iter().map(|i| rows[*i].law.strength()).collect();
        let place = |row: &usize| {
            let found = order.iter().position(|i| i == row);
            found.ok_or_else(|| invalid(format!("Row {row} of a group does not exist.")))
        };
        let sorted = groups.iter().map(|group| {
            Ok(RowGroup {
                rows: group.rows.iter().map(place).collect::<EResult<_>>()?,
                strength: group.strength,
            })
        });
        let limited = limit_rows(&alone, &sorted.collect::<EResult<Vec<_>>>()?)?;
        for (i, strength) in order.into_iter().zip(limited) {
            rows[i].law = rows[i].law.capped(strength);
        }
        Self::new(rows)
    }

    /// The rows, in the order given.
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// Largest compression, negative, and tension that the rows take, N.
    pub fn axial_range(&self) -> [Real; 2] {
        let total = |side: Side| {
            let rows = self.rows.iter().filter(|r| r.side == side);
            rows.map(|r| r.law.strength()).sum::<Real>()
        };
        [-total(Side::Compression), total(Side::Tension)]
    }

    /// Moment that the joint reaches with an axial force, N·m, toward positive moments: the
    /// plastic one, or that at the rotation where a row breaks, if it comes first. Zero when the
    /// axial force alone breaks a row.
    ///
    /// # Errors
    /// As [`Self::at`].
    pub fn strength(&self, axial: Real) -> EResult<Real> {
        let plastic = self.moment_strength(axial)?;
        Ok(match self.rotation_capacity(axial)? {
            None => plastic,
            Some(0.0) => 0.0,
            Some(rotation) => plastic.min(self.at(rotation, axial)?.moment),
        })
    }

    /// Rotation under a moment, N·m, with an axial force, N; `None` for a moment that no rotation
    /// reaches.
    ///
    /// # Errors
    /// As [`Self::at`].
    pub fn rotation(&self, moment: Real, axial: Real) -> EResult<Option<Real>> {
        finite(moment, "moment (N·m)")?;
        // The plastic moment itself is reached but for rounding.
        let enough = moment - 1e-12 * moment.abs();
        let below = |rotation: Real| Ok(self.at(rotation, axial)?.moment < enough);
        // The moment never falls when the rotation grows.
        let mut reach = 1e-6;
        while !below(-reach)? || below(reach)? {
            reach *= 2.0;
            if reach > 1e3 {
                return Ok(None);
            }
        }
        let (mut low, mut high) = (-reach, reach);
        for _ in 0..100 {
            let middle = low + (high - low) / 2.0;
            if below(middle)? {
                low = middle;
            } else {
                high = middle;
            }
        }
        Ok(Some(high))
    }

    /// State at a rotation, rad, with an axial force, N, that is tension when positive.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for an axial force past
    /// the strength of the rows.
    pub fn at(&self, rotation: Real, axial: Real) -> EResult<JointState> {
        finite(rotation, "rotation (rad)")?;
        self.check_axial(axial)?;
        // The sum of forces grows with the opening. These two openings leave every row fully
        // plastic in one direction or the other.
        let reach = self.rows.iter().fold(0.0, |m: Real, r| {
            m.max(r.law.end()[0] + (rotation * r.height).abs())
        });
        let sum = |opening: Real| self.forces(rotation, opening).iter().sum::<Real>();
        let (mut low, mut high) = (-reach, reach);
        loop {
            let middle = low + (high - low) / 2.0;
            if middle <= low || middle >= high {
                break;
            }
            if sum(middle) < axial {
                low = middle;
            } else {
                high = middle;
            }
        }
        // The laws are straight between two neighbors, so this ends the last digits.
        let (below, above) = (sum(low), sum(high));
        let share = if above > below {
            ((axial - below) / (above - below)).clamp(0.0, 1.0)
        } else {
            0.5
        };
        let opening = low + share * (high - low);
        let forces = self.forces(rotation, opening);
        let moment = self.rows.iter().zip(&forces);
        let broken = self.rows.iter().enumerate().filter(|(_, row)| {
            let deformation = row.deformation(rotation, opening);
            let limit = row.law.capacity.unwrap_or(Real::INFINITY);
            deformation > limit * (1.0 + 1e-9)
        });
        Ok(JointState {
            moment: moment.map(|(row, force)| row.height * force).sum(),
            opening,
            broken: broken.map(|(i, _)| i).collect(),
            forces,
        })
    }

    /// Rotation at which the first row breaks with an axial force, rad, turning toward positive
    /// moments; `None` if the rows yield forever.
    ///
    /// # Errors
    /// As [`Self::at`].
    pub fn rotation_capacity(&self, axial: Real) -> EResult<Option<Real>> {
        let broken = |rotation: Real| Ok(!self.at(rotation, axial)?.broken.is_empty());
        if broken(0.0)? {
            return Ok(Some(0.0));
        }
        let mut high = 1e-6;
        while !broken(high)? {
            high *= 2.0;
            if high > 1e3 {
                return Ok(None);
            }
        }
        let mut low = high / 2.0;
        if high <= 1e-6 {
            low = 0.0;
        }
        for _ in 0..80 {
            let middle = low + (high - low) / 2.0;
            if broken(middle)? {
                high = middle;
            } else {
                low = middle;
            }
        }
        Ok(Some(low))
    }

    /// Moment over rotation at the start, without axial force, N·m/rad, toward positive
    /// moments.
    ///
    /// # Errors
    /// `ENG-E-0010` when the rows cannot take a moment.
    pub fn initial_stiffness(&self) -> EResult<Real> {
        self.secant_stiffness(0.0)
    }

    /// Moment over rotation at some rotation, rad, without axial force, N·m/rad. It is the
    /// initial one while every row is in its first line.
    ///
    /// # Errors
    /// `ENG-E-0008` for a rotation that is not finite, and `ENG-E-0010` when the rows cannot
    /// take a moment.
    pub fn secant_stiffness(&self, rotation: Real) -> EResult<Real> {
        finite(rotation, "rotation (rad)")?;
        let first = self.rows.iter().map(|r| r.law.line[1][0]);
        let first = first.fold(Real::INFINITY, Real::min);
        let reach = self
            .rows
            .iter()
            .fold(0.0, |m: Real, r| m.max(r.height.abs()));
        if reach == 0.0 {
            return Err(invalid("The rows need different heights to take a moment."));
        }
        // Small enough for every row to be in its first line.
        let rotation = rotation.max(1e-3 * first / reach);
        positive(
            self.at(rotation, 0.0)?.moment / rotation,
            "moment stiffness of these rows",
        )
    }

    /// Plastic moment with an axial force, N·m, toward positive moments. It takes rows that
    /// yield for long enough; check the state at the rotation that this needs.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for an axial force past the strength of the rows.
    pub fn moment_strength(&self, axial: Real) -> EResult<Real> {
        self.check_axial(axial)?;
        // Rows in tension work from the top, and those in compression from the bottom. The
        // moment is the least of the work of the limits over all the axes of rotation.
        let work = |axis: Real| {
            let limits = self.rows.iter().map(|row| {
                let arm = match row.side {
                    Side::Tension => row.height - axis,
                    Side::Compression => axis - row.height,
                };
                arm.max(0.0) * row.law.strength()
            });
            limits.sum::<Real>() + axial * axis
        };
        let all = self.rows.iter().map(|row| work(row.height));
        Ok(all.fold(Real::INFINITY, Real::min))
    }

    fn check_axial(&self, axial: Real) -> EResult<()> {
        finite(axial, "axial force (N)")?;
        let [compression, tension] = self.axial_range();
        if axial > tension || axial < compression {
            return Err(invalid(format!(
                "The rows take an axial force from {compression} to {tension} N."
            )));
        }
        Ok(())
    }

    fn forces(&self, rotation: Real, opening: Real) -> Vec<Real> {
        let force = |row: &Row| {
            let force = row.law.force(row.deformation(rotation, opening));
            match row.side {
                Side::Tension => force,
                Side::Compression => -force,
            }
        };
        self.rows.iter().map(force).collect()
    }
}

impl Row {
    /// Deformation in the direction in which it works.
    fn deformation(&self, rotation: Real, opening: Real) -> Real {
        let apart = opening + rotation * self.height;
        match self.side {
            Side::Tension => apart,
            Side::Compression => -apart,
        }
    }
}

/// Strength that several rows cannot pass together, as when their yield lines join.
#[derive(Clone, Debug, PartialEq)]
pub struct RowGroup {
    /// Rows of the group.
    pub rows: Vec<usize>,
    /// Strength of all of them, N.
    pub strength: Real,
}

/// Strengths of the rows, N, once their groups limit them. Rows go in order from the one
/// farthest from the compression side; each takes what it can and leaves the rest to the next.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for negative strengths or a group with a row that does not
/// exist.
pub fn limit_rows(alone: &[Real], groups: &[RowGroup]) -> EResult<Vec<Real>> {
    for strength in alone {
        not_negative(*strength, "strength of a row (N)")?;
    }
    for group in groups {
        not_negative(group.strength, "strength of a group of rows (N)")?;
        if let Some(row) = group.rows.iter().find(|r| **r >= alone.len()) {
            return Err(invalid(format!("Row {row} of a group does not exist.")));
        }
    }
    let mut limited: Vec<Real> = Vec::with_capacity(alone.len());
    for (i, own) in alone.iter().enumerate() {
        let mut force = *own;
        for group in groups.iter().filter(|g| g.rows.contains(&i)) {
            let before = group.rows.iter().filter(|r| **r < i).map(|r| limited[*r]);
            force = force.min(group.strength - before.sum::<Real>());
        }
        limited.push(force.max(0.0));
    }
    Ok(limited)
}

/// Stiffness of parts that stretch or shorten, N/m: `n E A/L`, as bolts, plates, or a strip of
/// web between two flanges. `share` is what a code leaves of it for the spread of the stress, 1
/// in theory.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for values that are not positive.
pub fn bar_stiffness(
    count: usize,
    modulus: Real,
    [area, length]: [Real; 2],
    share: Real,
) -> EResult<Real> {
    if count == 0 {
        return Err(invalid("A component needs at least one part."));
    }
    Ok(count as Real
        * positive(modulus, "modulus of the component (Pa)")?
        * positive(area, "area of the component (m²)")?
        * positive(share, "share of the stiffness")?
        / positive(length, "length of the component (m)")?)
}
