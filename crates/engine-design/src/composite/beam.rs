//! Beam of two parts joined by connectors that slip: a slab on a steel beam, or two timbers.
use crate::{finite, invalid, positive};
use engine_core::{EResult, EngineError, Real};

/// Unknowns between a node and the next one: deflection, slope, and the axial displacement of
/// both parts at the node, and the two axial displacements halfway to the next.
const STRIDE: usize = 6;
/// Unknowns of an element: those of a stride and the four of the next node.
const SIZE: usize = 10;
/// Points and weights of the Gauss rule on 0 to 1, exact to degree 7.
const GAUSS: [(Real, Real); 4] = [
    (0.069_431_844_202_973_71, 0.173_927_422_568_726_93),
    (0.330_009_478_207_571_9, 0.326_072_577_431_273_07),
    (0.669_990_521_792_428_1, 0.326_072_577_431_273_07),
    (0.930_568_155_797_026_3, 0.173_927_422_568_726_93),
];
const MAX_ELEMENTS: usize = 5000;
const MAX_STEPS: usize = 100;

/// One of the two parts, elastic.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeamPart {
    /// Modulus times area, N.
    pub axial: Real,
    /// Modulus times second moment of area about its centroid, N·m².
    pub bending: Real,
    /// Height of its centroid, m, from any level that both parts share.
    pub centroid: Real,
}

/// Connectors along a stretch, spread evenly.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Connectors {
    /// Where they start and end, m.
    pub range: [Real; 2],
    /// Force per length and slip, N/m²; zero does not connect.
    pub stiffness: Real,
    /// Force per length that they keep while they slip more, N/m; none stays elastic.
    pub strength: Option<Real>,
}

/// Support of the beam.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeamSupport {
    /// Distance from the start, m.
    pub at: Real,
    /// Whether it also holds the slope and the ends of both parts.
    pub clamped: bool,
}

/// What acts at once. Forces are positive upward.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BeamLoad {
    /// Force per length between two places: `(from, to, force)`, m and N/m.
    pub uniform: Vec<(Real, Real, Real)>,
    /// Forces in one place: `(at, force)`, m and N.
    pub points: Vec<(Real, Real)>,
    /// Strain without stress of the first part less that of the second, such as the shrinkage
    /// of a slab, negative.
    pub strain: Real,
}

/// Composite beam ready for its loads.
#[derive(Clone, Debug)]
pub struct CompositeBeam {
    length: Real,
    parts: [BeamPart; 2],
    connectors: Vec<Connectors>,
    supports: Vec<BeamSupport>,
    elements: usize,
}

/// Place of a composite beam.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeamStation {
    /// Distance from the start, m.
    pub at: Real,
    /// Deflection, m, positive upward.
    pub deflection: Real,
    /// Total moment, N·m, positive when it compresses the top.
    pub moment: Real,
    /// Axial force of the first part, N, tension positive; the second one has the opposite,
    /// except between two clamped supports.
    pub axial: [Real; 2],
    /// Moment of each part about its own centroid, N·m.
    pub moments: [Real; 2],
    /// Displacement of the first part over the second at their joint, along the beam, m.
    pub slip: Real,
}

/// Force that a stretch of connectors passes under a load.
#[derive(Clone, Debug, PartialEq)]
pub struct ConnectorForces {
    /// Where the stretch starts and ends, m.
    pub range: [Real; 2],
    /// At the stations from its start to its end, both included: `(at, force)`, m and N/m, with
    /// the sign of the slip.
    pub forces: Vec<(Real, Real)>,
    /// The largest of them, with its place.
    pub largest: (Real, Real),
    /// The largest over the strength, if it has one: 1 where they yield.
    pub utilization: Option<Real>,
}

/// Matrix with a band, by rows from the diagonal.
struct Band {
    size: usize,
    values: Vec<Real>,
}

impl Band {
    fn new(size: usize) -> Self {
        Self {
            size,
            values: vec![0.0; size * SIZE],
        }
    }

    fn add(&mut self, i: usize, j: usize, value: Real) {
        if j >= i {
            self.values[i * SIZE + j - i] += value;
        }
    }

    /// Solves by Cholesky without roots; `None` if some direction has no stiffness.
    fn solve(mut self, mut b: Vec<Real>) -> Option<Vec<Real>> {
        let n = self.size;
        for i in 0..n {
            let pivot = self.values[i * SIZE];
            if pivot.is_nan() || pivot <= 0.0 {
                return None;
            }
            for k in 1..SIZE.min(n - i) {
                let ratio = self.values[i * SIZE + k] / pivot;
                if ratio == 0.0 {
                    continue;
                }
                for m in k..SIZE.min(n - i) {
                    self.values[(i + k) * SIZE + m - k] -= ratio * self.values[i * SIZE + m];
                }
                b[i + k] -= ratio * b[i];
            }
        }
        for i in (0..n).rev() {
            let known: Real = (1..SIZE.min(n - i))
                .map(|k| self.values[i * SIZE + k] * b[i + k])
                .sum();
            b[i] = (b[i] - known) / self.values[i * SIZE];
        }
        Some(b)
    }
}

/// Rates of the displacements of an element at a point.
struct Rates {
    /// Curvature, positive when it compresses the top.
    curvature: [Real; SIZE],
    /// Axial strain of each part.
    axial: [[Real; SIZE]; 2],
    /// Slip of the first part over the second.
    slip: [Real; SIZE],
    deflection: [Real; SIZE],
}

impl Rates {
    /// Cubic deflection, and axial displacements with a point in the middle, at a share `s`.
    /// The slope and the displacements are then of the same degree and slip has no locking.
    fn at(s: Real, h: Real, arm: Real) -> Self {
        let mut r = Self {
            curvature: [0.0; SIZE],
            axial: [[0.0; SIZE]; 2],
            slip: [0.0; SIZE],
            deflection: [0.0; SIZE],
        };
        let bend = [
            [
                1.0 - 3.0 * s * s + 2.0 * s * s * s,
                h * (s - 2.0 * s * s + s * s * s),
            ],
            [3.0 * s * s - 2.0 * s * s * s, h * (s * s * s - s * s)],
        ];
        let slope = [
            [(6.0 * s * s - 6.0 * s) / h, 1.0 - 4.0 * s + 3.0 * s * s],
            [(6.0 * s - 6.0 * s * s) / h, 3.0 * s * s - 2.0 * s],
        ];
        let curve = [
            [(12.0 * s - 6.0) / (h * h), (6.0 * s - 4.0) / h],
            [(6.0 - 12.0 * s) / (h * h), (6.0 * s - 2.0) / h],
        ];
        for (end, first) in [(0, 0), (1, STRIDE)] {
            for k in 0..2 {
                r.deflection[first + k] = bend[end][k];
                r.curvature[first + k] = curve[end][k];
                r.slip[first + k] = arm * slope[end][k];
            }
        }
        // Start, end, and middle.
        let along = [
            (2, (1.0 - s) * (1.0 - 2.0 * s), (4.0 * s - 3.0) / h),
            (STRIDE + 2, s * (2.0 * s - 1.0), (4.0 * s - 1.0) / h),
            (4, 4.0 * s * (1.0 - s), (4.0 - 8.0 * s) / h),
        ];
        for (place, value, rate) in along {
            for part in 0..2 {
                r.axial[part][place + part] = rate;
                r.slip[place + part] = if part == 0 { value } else { -value };
            }
        }
        r
    }
}

fn dot(a: &[Real; SIZE], b: &[Real]) -> Real {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

/// Whether a place is in the beam, with what the conversion of units rounds.
fn inside(place: Real, length: Real) -> bool {
    (-1e-9 * length..=length * (1.0 + 1e-9)).contains(&place)
}

impl CompositeBeam {
    /// Beam of some `length`, m, with its first part above or below the second.
    ///
    /// `elements` is how many equal pieces its length has at least; 200 is enough unless the
    /// connection is far stiffer than usual.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range or supports that do not hold it.
    pub fn new(
        length: Real,
        parts: [BeamPart; 2],
        connectors: Vec<Connectors>,
        supports: Vec<BeamSupport>,
        elements: usize,
    ) -> EResult<Self> {
        positive(length, "beam length (m)")?;
        for part in parts {
            positive(part.axial, "axial stiffness (N)")?;
            positive(part.bending, "bending stiffness (N·m²)")?;
            finite(part.centroid, "centroid (m)")?;
        }
        let inside = |v: Real| inside(v, length);
        for c in &connectors {
            let [from, to] = c.range;
            if !inside(from) || !inside(to) || from >= to {
                return Err(invalid(
                    "Connectors go from a place of the beam to a later one.",
                ));
            }
            if finite(c.stiffness, "connector stiffness (N/m²)")? < 0.0 {
                return Err(invalid(
                    "The stiffness of the connectors cannot be negative.",
                ));
            }
            if let Some(strength) = c.strength {
                positive(strength, "connector strength (N/m)")?;
            }
        }
        let mut ranges: Vec<_> = connectors.iter().map(|c| c.range).collect();
        ranges.sort_by(|a, b| a[0].total_cmp(&b[0]));
        if ranges.windows(2).any(|w| w[0][1] > w[1][0]) {
            return Err(invalid("The stretches of connectors cannot overlap."));
        }
        if !supports.iter().all(|s| inside(s.at)) {
            return Err(invalid("A support is out of the beam."));
        }
        let mut places: Vec<_> = supports.iter().map(|s| s.at).collect();
        places.sort_by(Real::total_cmp);
        if places.windows(2).any(|w| w[1] - w[0] < 1e-9 * length) {
            return Err(invalid("Two supports are in the same place."));
        }
        if places.len() < 2 && !supports.iter().any(|s| s.clamped) {
            return Err(invalid(
                "The beam needs two supports, or one that is clamped.",
            ));
        }
        if !(1..=MAX_ELEMENTS).contains(&elements) {
            return Err(invalid(format!(
                "A beam has from 1 to {MAX_ELEMENTS} elements."
            )));
        }
        Ok(Self {
            length,
            parts,
            connectors,
            supports,
            elements,
        })
    }

    /// The same beam while only its second part resists, as steel under a wet slab.
    #[must_use]
    pub fn second_alone(&self) -> Self {
        let mut alone = self.clone();
        alone.parts[0].bending = 0.0;
        alone.connectors.clear();
        alone
    }

    /// Bending stiffness without any connection and with a rigid one, N·m².
    pub fn stiffness(&self) -> [Real; 2] {
        let [a, b] = self.parts;
        let own = a.bending + b.bending;
        let arm = a.centroid - b.centroid;
        [
            own,
            own + arm * arm * a.axial * b.axial / (a.axial + b.axial),
        ]
    }

    /// Deflections, forces of each part, and slip under a load, at `stations` and wherever
    /// a support, a force, or a stretch of connectors is.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for a load out of the beam or not finite, and
    /// `ENG-E-0007` when the connectors do not find equilibrium.
    pub fn solve(&self, load: &BeamLoad, stations: &[Real]) -> EResult<Vec<BeamStation>> {
        let nodes = self.mesh(load, stations)?;
        let size = STRIDE * (nodes.len() - 1) + 4;
        let held = self.held(&nodes);
        let mut u = vec![0.0; size];
        let external = self.external(load, &nodes, size)?;
        let scale = external.iter().fold(0.0, |m: Real, v| m.max(v.abs()));
        let mut settled = false;
        for _ in 0..MAX_STEPS {
            let (k, left) = self.assemble(&nodes, &u, &external, &held);
            let worst = left.iter().fold(0.0, |m: Real, v| m.max(v.abs()));
            let step = k
                .solve(left.clone())
                .ok_or_else(|| invalid("The supports of the beam do not hold it."))?;
            let work: Real = step.iter().zip(&left).map(|(a, b)| a * b).sum();
            // Half the energy of the step against that of the load.
            let done: Real = u
                .iter()
                .zip(&external)
                .map(|(a, b)| a * b)
                .sum::<Real>()
                .abs();
            if worst <= 1e-11 * scale || work <= 1e-20 * done {
                settled = true;
                break;
            }
            // The energy of the connectors is convex: shorten the step while it overshoots.
            let mut share = 1.0;
            for _ in 0..30 {
                let next: Vec<_> = u.iter().zip(&step).map(|(u, s)| u + share * s).collect();
                let (_, rest) = self.assemble(&nodes, &next, &external, &held);
                let rate: Real = step.iter().zip(&rest).map(|(a, b)| a * b).sum();
                if rate >= -0.5 * work {
                    break;
                }
                share /= 2.0;
            }
            for (u, s) in u.iter_mut().zip(&step) {
                *u += share * s;
            }
        }
        if !settled {
            return Err(EngineError::new(
                "ENG-E-0007",
                "The connectors do not find equilibrium: they yield before they can share the load.",
            ));
        }
        Ok(self.read(&nodes, &u, load, stations))
    }

    /// Resistance of the connectors between a place and the nearest places without moment on
    /// its two sides, the least of both, N: what a section there can count on.
    ///
    /// A clamped support holds both parts, so a side that reaches one before a place without
    /// moment does not limit. `None` when neither side does, or some connectors have no
    /// strength given.
    pub fn connection(&self, found: &[BeamStation], at: Real) -> Option<Real> {
        let moment = |s: &BeamStation| s.moment;
        let most = found.iter().map(|s| moment(s).abs()).fold(0.0, Real::max);
        let (mut left, mut right) = (0.0, self.length);
        for pair in found.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            let (p, q) = (moment(a), moment(b));
            let zero = if p.abs() <= 1e-9 * most {
                a.at
            } else if q.abs() <= 1e-9 * most {
                b.at
            } else if (p > 0.0) != (q > 0.0) {
                a.at + (b.at - a.at) * p / (p - q)
            } else {
                continue;
            };
            if zero < at {
                left = Real::max(left, zero);
            } else if zero > at {
                right = Real::min(right, zero);
            }
        }
        // Beyond a clamped end there is nothing; at one inside, each side still counts.
        let near = 1e-9 * self.length;
        let held = |from: Real, to: Real, end: Real| {
            self.supports.iter().filter(|s| s.clamped).any(|s| {
                let ends = (s.at - end).abs() <= near && (at - end).abs() <= near;
                ends || (from - near <= s.at && s.at <= to + near && (s.at - at).abs() > near)
            })
        };
        let between = |from: Real, to: Real| -> Option<Real> {
            let mut sum = 0.0;
            for c in &self.connectors {
                let shared = c.range[1].min(to) - c.range[0].max(from);
                if shared > 0.0 && c.stiffness > 0.0 {
                    sum += c.strength? * shared;
                }
            }
            Some(sum)
        };
        let mut least = Real::INFINITY;
        for (from, to, end) in [(left, at, 0.0), (at, right, self.length)] {
            if !held(from, to, end) {
                least = least.min(between(from, to)?);
            }
        }
        least.is_finite().then_some(least)
    }

    /// Force of each stretch of connectors at the stations that [`Self::solve`] found, in the
    /// order given.
    pub fn connector_forces(&self, found: &[BeamStation]) -> Vec<ConnectorForces> {
        let near = 1e-9 * self.length;
        let stretch = |c: &Connectors| {
            let inside = |s: &&BeamStation| c.range[0] - near <= s.at && s.at <= c.range[1] + near;
            let force = |s: &BeamStation| {
                let elastic = c.stiffness * s.slip;
                c.strength
                    .map_or(elastic, |most| elastic.clamp(-most, most))
            };
            let forces: Vec<_> = found
                .iter()
                .filter(inside)
                .map(|s| (s.at, force(s)))
                .collect();
            let largest = forces
                .iter()
                .fold((c.range[0], 0.0), |most: (Real, Real), f| {
                    if f.1.abs() > most.1.abs() {
                        *f
                    } else {
                        most
                    }
                });
            ConnectorForces {
                range: c.range,
                utilization: c.strength.map(|strength| largest.1.abs() / strength),
                forces,
                largest,
            }
        };
        self.connectors.iter().map(stretch).collect()
    }

    fn mesh(&self, load: &BeamLoad, stations: &[Real]) -> EResult<Vec<Real>> {
        let mut marks = vec![0.0, self.length];
        finite(load.strain, "free strain")?;
        for (from, to, force) in &load.uniform {
            finite(*force, "load (N/m)")?;
            if from >= to {
                return Err(invalid("A uniform load goes from a place to a later one."));
            }
            marks.extend([*from, *to]);
        }
        for (at, force) in &load.points {
            finite(*force, "load (N)")?;
            marks.push(*at);
        }
        marks.extend(stations);
        if marks.iter().any(|m| !inside(*m, self.length)) {
            return Err(invalid("A load or a station is out of the beam."));
        }
        marks.extend(self.supports.iter().map(|s| s.at));
        marks.extend(self.connectors.iter().flat_map(|c| c.range));
        marks.sort_by(Real::total_cmp);
        marks.dedup_by(|b, a| *b - *a < 1e-9 * self.length);
        if let Some(last) = marks.last_mut() {
            *last = self.length;
        }
        let longest = self.length / self.elements as Real;
        marks[0] = 0.0;
        let mut nodes = vec![0.0];
        for pair in marks.windows(2) {
            let count = ((pair[1] - pair[0]) / longest * (1.0 - 1e-9))
                .ceil()
                .max(1.0) as usize;
            for i in 1..count {
                nodes.push(pair[0] + (pair[1] - pair[0]) * i as Real / count as Real);
            }
            nodes.push(pair[1]);
        }
        Ok(nodes)
    }

    /// Index of the node nearest to a place.
    fn node(nodes: &[Real], at: Real) -> usize {
        let after = nodes.partition_point(|x| *x < at).min(nodes.len() - 1);
        let before = after.saturating_sub(1);
        if at - nodes[before] < nodes[after] - at {
            before
        } else {
            after
        }
    }

    fn held(&self, nodes: &[Real]) -> Vec<bool> {
        let mut held = vec![false; STRIDE * (nodes.len() - 1) + 4];
        for s in &self.supports {
            let first = STRIDE * Self::node(nodes, s.at);
            held[first] = true;
            if s.clamped {
                held[first + 1..first + 4].fill(true);
            }
        }
        if !self.supports.iter().any(|s| s.clamped) {
            held[3] = true;
            // Without connection nothing else holds the first part along the beam.
            held[2] = self.connectors.iter().all(|c| c.stiffness == 0.0);
        }
        held
    }

    fn external(&self, load: &BeamLoad, nodes: &[Real], size: usize) -> EResult<Vec<Real>> {
        let mut force = vec![0.0; size];
        for (at, value) in &load.points {
            force[STRIDE * Self::node(nodes, *at)] += value;
        }
        for (e, pair) in nodes.windows(2).enumerate() {
            let (h, middle) = (pair[1] - pair[0], (pair[0] + pair[1]) / 2.0);
            let acts = load.uniform.iter().filter(|u| u.0 < middle && middle < u.1);
            let q: Real = acts.map(|u| u.2).sum();
            for (s, weight) in GAUSS {
                let r = Rates::at(s, h, 0.0);
                for i in 0..SIZE {
                    force[STRIDE * e + i] += weight
                        * h
                        * (q * r.deflection[i] + self.parts[0].axial * load.strain * r.axial[0][i]);
                }
            }
        }
        for value in &force {
            finite(*value, "load of the beam")?;
        }
        Ok(force)
    }

    fn connectors_at(&self, x: Real) -> Option<&Connectors> {
        self.connectors
            .iter()
            .find(|c| c.range[0] < x && x < c.range[1])
    }

    /// Internal forces and stiffness of an element.
    fn element(&self, [from, to]: [Real; 2], u: &[Real]) -> ([Real; SIZE], [[Real; SIZE]; SIZE]) {
        let h = to - from;
        let arm = self.parts[0].centroid - self.parts[1].centroid;
        let own = self.parts[0].bending + self.parts[1].bending;
        let joint = self.connectors_at((from + to) / 2.0);
        let (mut f, mut k) = ([0.0; SIZE], [[0.0; SIZE]; SIZE]);
        for (s, weight) in GAUSS {
            let r = Rates::at(s, h, arm);
            let w = weight * h;
            let mut add = |shape: &[Real; SIZE], force: Real, stiffness: Real| {
                for i in 0..SIZE {
                    f[i] += w * force * shape[i];
                    for j in 0..SIZE {
                        k[i][j] += w * stiffness * shape[i] * shape[j];
                    }
                }
            };
            add(&r.curvature, own * dot(&r.curvature, u), own);
            for (part, axial) in self.parts.iter().zip(&r.axial) {
                add(axial, part.axial * dot(axial, u), part.axial);
            }
            if let Some(c) = joint {
                let force = c.stiffness * dot(&r.slip, u);
                match c.strength {
                    // A trace of stiffness holds what has yielded whole.
                    Some(most) if force.abs() > most => {
                        add(&r.slip, most * force.signum(), 1e-7 * c.stiffness);
                    }
                    _ => add(&r.slip, force, c.stiffness),
                }
            }
        }
        (f, k)
    }

    /// Stiffness and forces that are missing at some displacements.
    fn assemble(
        &self,
        nodes: &[Real],
        u: &[Real],
        external: &[Real],
        held: &[bool],
    ) -> (Band, Vec<Real>) {
        let mut band = Band::new(external.len());
        let mut left = external.to_vec();
        for (e, pair) in nodes.windows(2).enumerate() {
            let first = STRIDE * e;
            let (f, k) = self.element([pair[0], pair[1]], &u[first..first + SIZE]);
            for i in 0..SIZE {
                left[first + i] -= f[i];
                for j in i..SIZE {
                    if !held[first + i] && !held[first + j] {
                        band.add(first + i, first + j, k[i][j]);
                    }
                }
            }
        }
        for (i, held) in held.iter().enumerate() {
            if *held {
                band.add(i, i, 1.0);
                left[i] = 0.0;
            }
        }
        (band, left)
    }

    fn read(
        &self,
        nodes: &[Real],
        u: &[Real],
        load: &BeamLoad,
        stations: &[Real],
    ) -> Vec<BeamStation> {
        let arm = self.parts[0].centroid - self.parts[1].centroid;
        let own = self.stiffness()[0];
        // The loads that act on the element go with its forces at the nodes.
        let mut wanted = vec![stations.is_empty(); nodes.len()];
        for at in stations {
            wanted[Self::node(nodes, *at)] = true;
        }
        for s in &self.supports {
            wanted[Self::node(nodes, s.at)] = true;
        }
        for (at, _) in &load.points {
            wanted[Self::node(nodes, *at)] = true;
        }
        for at in self.connectors.iter().flat_map(|c| c.range) {
            wanted[Self::node(nodes, at)] = true;
        }
        let free = self.parts[0].axial * load.strain;
        let mut found = Vec::new();
        for i in (0..nodes.len()).filter(|i| wanted[*i]) {
            // From the element before, or the first one.
            let e = i.saturating_sub(1);
            let pair = [nodes[e], nodes[e + 1]];
            let first = STRIDE * e;
            let (mut f, _) = self.element(pair, &u[first..first + SIZE]);
            let (h, middle) = (pair[1] - pair[0], (pair[0] + pair[1]) / 2.0);
            let acts = load.uniform.iter().filter(|u| u.0 < middle && middle < u.1);
            let q: Real = acts.map(|u| u.2).sum();
            for (s, weight) in GAUSS {
                let r = Rates::at(s, h, 0.0);
                for (f, (d, a)) in f.iter_mut().zip(r.deflection.iter().zip(&r.axial[0])) {
                    *f -= weight * h * (q * d + free * a);
                }
            }
            let (place, sign) = if i == 0 { (0, -1.0) } else { (STRIDE, 1.0) };
            let bending = sign * f[place + 1];
            let axial = [sign * f[place + 2], sign * f[place + 3]];
            let at = STRIDE * i;
            let share = |part: usize| bending * self.parts[part].bending / own;
            let levels = [self.parts[0].centroid, self.parts[1].centroid];
            // About the centroid of the second part when both axial forces do not cancel.
            let moment = bending - axial[0] * (levels[0] - levels[1]);
            found.push(BeamStation {
                at: nodes[i],
                deflection: u[at],
                moment,
                axial,
                moments: [share(0), share(1)],
                slip: u[at + 2] - u[at + 3] + arm * u[at + 1],
            });
        }
        found
    }
}
