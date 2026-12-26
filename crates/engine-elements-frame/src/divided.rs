//! A frame member divided into equal parts by interior nodes, seen from outside as one.
use crate::{invalid, vector};
use engine_contracts::{
    Element, ElementCtx, ElementOutput, ElementResponse, GeometricOutput, MassKind, MemberLoad,
    SectionReference,
};
use engine_core::{ContractId, Dof, EResult, Real};
use engine_linalg::DMat;

/// Numbers of parts a member can have. Powers of two place the joints, and the loads and
/// stations of each part, without rounding.
pub const MEMBER_PARTS: [usize; 4] = [1, 2, 4, 8];

/// Straight frame member made of equal parts in a row.
///
/// The cubic deflection of a frame is exact for its own bending, but not for the axial
/// force acting on it: the error of Kg falls 16 times when the member is halved. The
/// nodes are both ends and then the joints from i to j. Loads, stations, and end actions
/// are those of the whole member, so nothing outside needs to know the parts.
/// Derivation in provenance/ENG-ELM-011.md.
pub struct DividedMember {
    whole: Box<dyn Element>,
    parts: Vec<Box<dyn Element>>,
}

impl DividedMember {
    /// `whole` is the member without division: it checks the loads and gives its kind.
    /// The first and the last part carry its releases and its rigid arms.
    /// ENG-E-0010 unless every part has two nodes, the DOFs of `whole`, and no history,
    /// and their number is in [`MEMBER_PARTS`].
    pub fn new(whole: Box<dyn Element>, parts: Vec<Box<dyn Element>>) -> EResult<Self> {
        let fits = |e: &dyn Element| {
            e.n_nodes() == 2 && e.state_len() == 0 && e.dofs_per_node() == whole.dofs_per_node()
        };
        if parts.len() < 2
            || !MEMBER_PARTS.contains(&parts.len())
            || !fits(whole.as_ref())
            || !parts.iter().all(|p| fits(p.as_ref()))
        {
            return Err(invalid(
                "Divided member: requires 2, 4, or 8 frame parts without history.",
            ));
        }
        Ok(Self { whole, parts })
    }

    /// Coordinates of the joints that divide `span` into `parts` equal parts.
    pub fn joint_coordinates(span: [[Real; 3]; 2], parts: usize) -> Vec<[Real; 3]> {
        let [a, b] = span;
        (1..parts)
            .map(|k| {
                let r = k as Real / parts as Real;
                std::array::from_fn(|i| a[i] * (1.0 - r) + b[i] * r)
            })
            .collect()
    }

    /// Start and end x/L of a part.
    fn range(&self, part: usize) -> [Real; 2] {
        let count = self.parts.len() as Real;
        [part as Real / count, (part + 1) as Real / count]
    }

    /// Positions of both nodes of a part in the context of the member.
    fn ends(&self, part: usize) -> [usize; 2] {
        [
            if part == 0 { 0 } else { part + 1 },
            if part + 1 == self.parts.len() {
                1
            } else {
                part + 2
            },
        ]
    }

    /// Entries of a part in the vectors of the member.
    fn entries(&self, part: usize) -> Vec<usize> {
        let n = self.dofs_per_node().len();
        self.ends(part)
            .into_iter()
            .flat_map(|node| node * n..(node + 1) * n)
            .collect()
    }

    fn check(&self, ctx: &ElementCtx<'_>) -> EResult<()> {
        if ctx.coords.len() != self.n_nodes() {
            return Err(invalid("Divided member: one coordinate per node required."));
        }
        Ok(())
    }

    /// Calls `f` with every part, its context, and its entries of the member vectors.
    fn each(
        &self,
        ctx: &ElementCtx<'_>,
        mut f: impl FnMut(usize, &dyn Element, &ElementCtx<'_>, &[usize]) -> EResult<()>,
    ) -> EResult<()> {
        self.check(ctx)?;
        for (index, part) in self.parts.iter().enumerate() {
            let coords = self.ends(index).map(|node| ctx.coords[node]);
            let ctx = ElementCtx {
                coords: &coords,
                ..*ctx
            };
            f(index, part.as_ref(), &ctx, &self.entries(index))?;
        }
        Ok(())
    }

    /// Adds up one matrix per part; None if a part has none.
    fn matrix(
        &self,
        ctx: &ElementCtx<'_>,
        mut of: impl FnMut(usize, &dyn Element, &ElementCtx<'_>, &[usize]) -> EResult<Option<DMat>>,
    ) -> EResult<Option<DMat>> {
        let size = self.size();
        let mut sum = vec![0.0; size * size];
        let mut complete = true;
        self.each(ctx, |index, part, ctx, entries| {
            let Some(m) = of(index, part, ctx, entries)? else {
                complete = false;
                return Ok(());
            };
            for (&r, row) in entries.iter().zip(m.values().chunks_exact(entries.len())) {
                for (&c, value) in entries.iter().zip(row) {
                    sum[size * r + c] += value;
                }
            }
            Ok(())
        })?;
        complete.then(|| DMat::new(size, size, sum)).transpose()
    }

    fn size(&self) -> usize {
        self.n_nodes() * self.dofs_per_node().len()
    }

    /// Part of the span loads that acts inside a part, with its own positions.
    fn loads_on(&self, part: usize, loads: &[MemberLoad]) -> EResult<Vec<MemberLoad>> {
        let [from, to] = self.range(part);
        let own = |position: Real| (position - from) / (to - from);
        let mut out = Vec::new();
        for load in loads {
            load.check_positions()?;
            match *load {
                MemberLoad::Trapezoidal {
                    start,
                    end,
                    force_per_length_start: a,
                    force_per_length_end: b,
                } => {
                    let (first, last) = (start.max(from), end.min(to));
                    if first >= last {
                        continue;
                    }
                    let at = |position: Real| {
                        let t = (position - start) / (end - start);
                        std::array::from_fn(|i| a[i] * (1.0 - t) + b[i] * t)
                    };
                    out.push(MemberLoad::Trapezoidal {
                        start: own(first),
                        end: own(last),
                        force_per_length_start: at(first),
                        force_per_length_end: at(last),
                    });
                }
                MemberLoad::Point {
                    position,
                    force,
                    moment,
                } => {
                    // At a joint it is a nodal load of the joint.
                    if from < position && position < to {
                        out.push(MemberLoad::Point {
                            position: own(position),
                            force,
                            moment,
                        });
                    }
                }
                // The same intensity, or a load that the part itself rejects.
                _ => out.push(load.clone()),
            }
        }
        Ok(out)
    }

    /// Vector from the start of the member to its end.
    fn whole_span(&self, ctx: &ElementCtx<'_>) -> EResult<[Real; 3]> {
        let span = self.span(ctx)?;
        let [a, b] = span[..] else {
            return Err(invalid("Divided member: two ends required."));
        };
        Ok(std::array::from_fn(|i| b[i] - a[i]))
    }

    /// Loads of [`SectionReference::inside`] on a part: those in it, and those before it, whose
    /// sum crosses its start.
    fn inside_on(
        &self,
        part: usize,
        span: [Real; 3],
        loads: &[MemberLoad],
    ) -> EResult<Vec<MemberLoad>> {
        let mut out = self.loads_on(part, loads)?;
        let from = self.range(part)[0];
        let (mut force, mut moment) = ([0.0; 3], [0.0; 3]);
        for load in loads {
            let MemberLoad::Point {
                position,
                force: f,
                moment: m,
            } = load
            else {
                continue;
            };
            if part > 0 && *position <= from {
                let arm = span.map(|v| v * (position - from));
                for i in 0..3 {
                    let (j, k) = ((i + 1) % 3, (i + 2) % 3);
                    force[i] += f[i];
                    moment[i] += m[i] + arm[j] * f[k] - arm[k] * f[j];
                }
            }
        }
        if [force, moment].as_flattened().iter().any(|v| *v != 0.0) {
            out.push(MemberLoad::Point {
                // A load at the very end belongs to the joint, which already has it.
                position: 1e-12,
                force,
                moment,
            });
        }
        Ok(out)
    }

    /// Part of each station; the one before a joint owns it, as a load at the joint acts
    /// right after its section.
    fn part_at(&self, station: Real) -> usize {
        (0..self.parts.len() - 1)
            .find(|&part| station <= self.range(part)[1])
            .unwrap_or(self.parts.len() - 1)
    }

    /// Recovers every part at its own stations and joins the results in the order asked.
    fn join<T: Clone>(
        &self,
        ctx: &ElementCtx<'_>,
        stations: &[Real],
        mut recover: impl FnMut(
            usize,
            &dyn Element,
            &ElementCtx<'_>,
            &[usize],
            &[Real],
        ) -> EResult<(ElementOutput, Vec<T>)>,
    ) -> EResult<(ElementOutput, Vec<T>)> {
        vector(stations, stations.len(), "Station x/L")?;
        let n = self.dofs_per_node().len();
        let mut end_forces_local = Vec::with_capacity(2 * n);
        let mut found = Vec::with_capacity(stations.len());
        self.each(ctx, |index, part, ctx, entries| {
            let [from, to] = self.range(index);
            let asked: Vec<_> = (0..stations.len())
                .filter(|&i| self.part_at(stations[i]) == index)
                .collect();
            let own: Vec<_> = asked
                .iter()
                .map(|&i| (stations[i] - from) / (to - from))
                .collect();
            let (output, extra) = recover(index, part, ctx, entries, &own)?;
            if index == 0 {
                end_forces_local.extend(&output.end_forces_local[..n]);
            }
            if index + 1 == self.parts.len() {
                end_forces_local.extend(&output.end_forces_local[n..]);
            }
            for ((i, mut station), extra) in asked.into_iter().zip(output.stations).zip(extra) {
                station.position = stations[i];
                found.push((i, station, extra));
            }
            Ok(())
        })?;
        found.sort_by_key(|(i, ..)| *i);
        let (stations, extra) = found.into_iter().map(|(_, s, e)| (s, e)).unzip();
        Ok((
            ElementOutput {
                end_forces_local,
                stations,
            },
            extra,
        ))
    }
}

fn pick(u: &[Real], entries: &[usize]) -> Vec<Real> {
    entries.iter().map(|&i| u[i]).collect()
}

impl Element for DividedMember {
    fn kind(&self) -> &'static str {
        self.whole.kind()
    }
    fn contract(&self) -> ContractId {
        self.whole.contract()
    }
    fn n_nodes(&self) -> usize {
        self.parts.len() + 1
    }
    fn dofs_per_node(&self) -> &'static [Dof] {
        self.whole.dofs_per_node()
    }
    fn joints(&self) -> Vec<Real> {
        (1..self.parts.len()).map(|k| self.range(k)[0]).collect()
    }
    fn span(&self, ctx: &ElementCtx<'_>) -> EResult<Vec<[Real; 3]>> {
        self.check(ctx)?;
        self.whole.span(&ElementCtx {
            coords: &ctx.coords[..2],
            ..*ctx
        })
    }
    fn respond(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
    ) -> EResult<ElementResponse> {
        vector(u_e, self.size(), "u_e (m/rad)")?;
        let mut internal_force = vec![0.0; self.size()];
        let tangent = self.matrix(ctx, |_, part, ctx, entries| {
            let response = part.respond(ctx, &pick(u_e, entries), committed)?;
            for (&i, value) in entries.iter().zip(response.internal_force) {
                internal_force[i] += value;
            }
            Ok(Some(response.tangent))
        })?;
        Ok(ElementResponse {
            internal_force,
            tangent: tangent.ok_or_else(|| invalid("Divided member: no stiffness."))?,
            trial_state: vec![],
        })
    }
    fn mass(&self, ctx: &ElementCtx<'_>, kind: MassKind) -> EResult<Option<DMat>> {
        self.matrix(ctx, |_, part, ctx, _| part.mass(ctx, kind))
    }
    fn self_weight(&self, acceleration: [Real; 3]) -> EResult<MemberLoad> {
        self.whole.self_weight(acceleration)
    }
    fn geometric_stiffness(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
    ) -> EResult<Option<DMat>> {
        self.loaded_geometric_stiffness(ctx, u_e, committed, &[])
    }
    fn loaded_geometric_stiffness(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
    ) -> EResult<Option<DMat>> {
        vector(u_e, self.size(), "u_e (m/rad)")?;
        self.matrix(ctx, |index, part, ctx, entries| {
            let loads = self.loads_on(index, loads)?;
            part.loaded_geometric_stiffness(ctx, &pick(u_e, entries), committed, &loads)
        })
    }
    fn geometric_recover(
        &self,
        ctx: &ElementCtx<'_>,
        (reference, loads): (&[Real], &[MemberLoad]),
        u_e: &[Real],
        committed: &[Real],
        stations: &[Real],
    ) -> EResult<Option<GeometricOutput>> {
        vector(u_e, self.size(), "u_e (m/rad)")?;
        vector(reference, self.size(), "Reference u_e (m/rad)")?;
        let (added, inclined_axial) =
            self.join(ctx, stations, |index, part, ctx, entries, stations| {
                let loads = self.loads_on(index, loads)?;
                let reference = pick(reference, entries);
                let u = pick(u_e, entries);
                let found = part
                    .geometric_recover(ctx, (&reference, &loads), &u, committed, stations)?
                    .ok_or_else(|| crate::unsupported("A part does not recover its Kg."))?;
                Ok((found.added, found.inclined_axial))
            })?;
        Ok(Some(GeometricOutput {
            added,
            inclined_axial,
        }))
    }
    fn lateral_stiffness(
        &self,
        ctx: &ElementCtx<'_>,
        reference: &SectionReference<'_>,
    ) -> EResult<Option<DMat>> {
        let first = self.whole_span(ctx)?;
        self.matrix(ctx, |index, part, ctx, entries| {
            let u = pick(reference.displacements, entries);
            let loads = self.loads_on(index, reference.loads)?;
            let inside = self.inside_on(index, first, reference.inside)?;
            let own = SectionReference {
                displacements: &u,
                loads: &loads,
                inside: &inside,
            };
            part.lateral_stiffness(ctx, &own)
        })
    }
    fn lateral_recover(
        &self,
        ctx: &ElementCtx<'_>,
        reference: &SectionReference<'_>,
        u_e: &[Real],
        stations: &[Real],
    ) -> EResult<Option<ElementOutput>> {
        vector(u_e, self.size(), "u_e (m/rad)")?;
        let first = self.whole_span(ctx)?;
        let mut complete = true;
        let (found, _) = self.join(ctx, stations, |index, part, ctx, entries, stations| {
            let u = pick(reference.displacements, entries);
            let loads = self.loads_on(index, reference.loads)?;
            let inside = self.inside_on(index, first, reference.inside)?;
            let own = SectionReference {
                displacements: &u,
                loads: &loads,
                inside: &inside,
            };
            let found = part.lateral_recover(ctx, &own, &pick(u_e, entries), stations)?;
            complete &= found.is_some();
            let none = ElementOutput {
                end_forces_local: vec![0.0; entries.len()],
                stations: vec![],
            };
            Ok((found.unwrap_or(none), vec![(); stations.len()]))
        })?;
        Ok(complete.then_some(found))
    }
    fn load_vector(&self, ctx: &ElementCtx<'_>, load: &MemberLoad) -> EResult<Vec<Real>> {
        self.check(ctx)?;
        // The member without division decides what it accepts.
        self.whole.load_vector(
            &ElementCtx {
                coords: &ctx.coords[..2],
                ..*ctx
            },
            load,
        )?;
        let mut out = vec![0.0; self.size()];
        self.each(ctx, |index, part, ctx, entries| {
            for load in self.loads_on(index, std::slice::from_ref(load))? {
                for (&i, value) in entries.iter().zip(part.load_vector(ctx, &load)?) {
                    out[i] += value;
                }
            }
            Ok(())
        })?;
        if let MemberLoad::Point {
            position,
            force,
            moment,
        } = *load
        {
            if let Some(joint) = self.joints().iter().position(|&joint| joint == position) {
                let dofs = self.dofs_per_node();
                for (value, dof) in out[(joint + 2) * dofs.len()..].iter_mut().zip(dofs) {
                    let i = dof.index();
                    *value += if i < 3 { force[i] } else { moment[i - 3] };
                }
            }
        }
        Ok(out)
    }
    fn recover(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
        stations: &[Real],
    ) -> EResult<ElementOutput> {
        vector(u_e, self.size(), "u_e (m/rad)")?;
        let (output, _) = self.join(ctx, stations, |index, part, ctx, entries, stations| {
            let loads = self.loads_on(index, loads)?;
            let output = part.recover(ctx, &pick(u_e, entries), committed, &loads, stations)?;
            Ok((output, vec![(); stations.len()]))
        })?;
        Ok(output)
    }
}
