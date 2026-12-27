//! Face of a rectangular tube loaded by a stiff piece welded to it.
use super::{least, Mechanism, Node, Pattern};
use crate::model::Point;
use crate::{finite, invalid, not_negative, positive};
use engine_core::{EResult, Real};

/// Most strips in half a side that turns.
const STRIPS: usize = 3;

/// Long face between two side walls, and the rectangle welded to it.
///
/// The face yields along the walls and around the rectangle. These patterns suit a rectangle
/// clearly narrower than the face; near the full width, punching or the walls govern, and this
/// strength grows without bound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TubeFace {
    /// Distance between the yield lines at the walls, m.
    pub width: Real,
    /// Size of the rectangle across and along the tube, m; one of them may be 0, for a plate.
    pub patch: [Real; 2],
    /// Distance from the middle of the face to that of the rectangle, m.
    pub offset: Real,
}

/// Strengths of a tube face, each one alone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TubeStrength {
    /// Normal to the face, N.
    pub force: Real,
    /// Along the tube, N·m; `None` for a plate across it.
    pub moment_along: Option<Real>,
    /// Across the tube, N·m; `None` for a plate along it.
    pub moment_across: Option<Real>,
}

impl TubeStrength {
    /// Share of the strength that a force and both moments use together: up to 1 the face
    /// resists.
    ///
    /// The shares add up. The plastic limit is a convex surface through the three strengths, so
    /// the plane between them is inside it, and the sum is safe with these patterns.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a moment that the plate
    /// has no size to take.
    pub fn used(&self, force: Real, moments: [Real; 2]) -> EResult<Real> {
        let mut used = finite(force, "force on the face (N)")?.abs() / self.force;
        for (moment, strength) in moments.iter().zip([self.moment_along, self.moment_across]) {
            let moment = finite(*moment, "moment on the face (N·m)")?.abs();
            match strength {
                Some(strength) => used += moment / strength,
                None if moment == 0.0 => {}
                None => {
                    return Err(invalid(
                        "A plate has no size to take the moment across its own line.",
                    ))
                }
            }
        }
        Ok(used)
    }
}

/// How the rectangle moves.
#[derive(Clone, Copy, PartialEq)]
enum Move {
    Out,
    TurnAlong,
    TurnAcross,
}

impl TubeFace {
    /// Pattern for a force normal to the face. Its work times the plastic moment per width is
    /// the force, N.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for sizes out of range or a rectangle that does not fit.
    pub fn force(&self) -> EResult<Pattern> {
        self.search(Move::Out)
    }

    /// Pattern for a moment that turns the rectangle along the tube, pulling one end and
    /// pushing the other. Its work times the plastic moment per width is the moment, N·m.
    ///
    /// # Errors
    /// As [`Self::force`], and `ENG-E-0010` for a rectangle without length along the tube.
    pub fn moment_along(&self) -> EResult<Pattern> {
        if self.patch[1] == 0.0 {
            return Err(invalid(
                "A plate across the tube has no length to take this moment.",
            ));
        }
        self.search(Move::TurnAlong)
    }

    /// Pattern for a moment that turns the rectangle across the tube, pulling one side and
    /// pushing the other. Its work times the plastic moment per width is the moment, N·m.
    ///
    /// # Errors
    /// As [`Self::force`], and `ENG-E-0010` for a rectangle without width.
    pub fn moment_across(&self) -> EResult<Pattern> {
        if self.patch[0] == 0.0 {
            return Err(invalid(
                "A plate along the tube has no width to take this moment.",
            ));
        }
        self.search(Move::TurnAcross)
    }

    /// The strengths for a plastic moment per width, N·m/m.
    ///
    /// # Errors
    /// As [`Self::force`].
    pub fn strength(&self, plastic_moment: Real) -> EResult<TubeStrength> {
        positive(plastic_moment, "plastic moment per width (N·m/m)")?;
        let moment = |size: Real, how: Move| match size > 0.0 {
            true => Ok(Some(self.search(how)?.work * plastic_moment)),
            false => Ok(None),
        };
        Ok(TubeStrength {
            force: self.force()?.work * plastic_moment,
            moment_along: moment(self.patch[1], Move::TurnAlong)?,
            moment_across: moment(self.patch[0], Move::TurnAcross)?,
        })
    }

    /// Checks the sizes without searching.
    ///
    /// # Errors
    /// As [`Self::force`].
    pub fn check(&self) -> EResult<()> {
        positive(self.width, "width of the face (m)")?;
        not_negative(self.patch[0], "rectangle across the tube (m)")?;
        not_negative(self.patch[1], "rectangle along the tube (m)")?;
        finite(self.offset, "offset of the rectangle (m)")?;
        if self.patch[0] / 2.0 + self.offset.abs() >= self.width / 2.0 {
            return Err(invalid(
                "The rectangle must fit between the walls; check its width and offset.",
            ));
        }
        Ok(())
    }

    /// Work of the pattern for a force whose hinges are not farther than a distance from the
    /// rectangle, m.
    pub(super) fn force_within(&self, reach: Real) -> EResult<Real> {
        self.check()?;
        let low = (1e-3 * self.width).min(reach / 2.0);
        let work = |p: &[Real]| self.mechanism(Move::Out, p).work();
        Ok(least(&[[low, reach]], work)?.1)
    }

    fn search(&self, how: Move) -> EResult<Pattern> {
        self.check()?;
        let reach = [1e-3 * self.width, 3.0 * self.width];
        let mut best: Option<Pattern> = None;
        // A side that turns is folded in more strips when the rectangle is long.
        let strips = if how == Move::Out { 1 } else { STRIPS };
        for strips in 1..=strips {
            let mut bounds = vec![reach];
            bounds.resize(strips, [0.05, 0.95]);
            let (at, work) = least(&bounds, |p| self.mechanism(how, p).work())?;
            if best.as_ref().is_some_and(|b| work >= b.work * (1.0 - 1e-9)) {
                break;
            }
            best = Some(Pattern {
                work,
                mechanism: self.mechanism(how, &at),
            });
        }
        best.ok_or_else(|| invalid("The face has no pattern."))
    }

    /// Pattern whose hinges across the tube are at a distance `p[0]` from the rectangle. The
    /// other values divide in strips each half of the sides that turn: the first one is the
    /// share of the half in the first strip, the next one that of the rest, and so on. x goes
    /// along the tube and y across it.
    fn mechanism(&self, how: Move, p: &[Real]) -> Mechanism {
        let [across, along] = self.patch;
        let (x, low, high) = (
            along / 2.0,
            self.offset - across / 2.0,
            self.offset + across / 2.0,
        );
        let wall = self.width / 2.0;
        let on = |at: Point| Node {
            at,
            lift: match how {
                Move::Out => 1.0,
                Move::TurnAlong => at[0],
                Move::TurnAcross => at[1] - self.offset,
            },
        };
        let off = |at: Point| Node { at, lift: 0.0 };
        let far = x + p[0];
        // Corners of the rectangle counterclockwise, and behind each one its point at a wall.
        let mut nodes = vec![
            on([-x, low]),
            on([x, low]),
            on([x, high]),
            on([-x, high]),
            off([-far, -wall]),
            off([far, -wall]),
            off([far, wall]),
            off([-far, wall]),
        ];
        let mut cuts = vec![0.0];
        for share in &p[1..] {
            let last = cuts[cuts.len() - 1];
            cuts.push(last + share * (1.0 - last));
        }
        let mut pieces = Vec::new();
        let mut fixed = Vec::new();
        let mut loaded = Vec::new();
        for i in 0..4 {
            let j = (i + 1) % 4;
            loaded.push(i);
            let along_tube = i % 2 == 0;
            let turns = matches!(
                (how, along_tube),
                (Move::TurnAlong, true) | (Move::TurnAcross, false)
            );
            if !turns {
                let length = if along_tube { along } else { across };
                pieces.push(if length > 0.0 {
                    vec![i, i + 4, j + 4, j]
                } else {
                    vec![i, i + 4, j + 4]
                });
                fixed.push([i + 4, j + 4]);
                continue;
            }
            // The middle of the side does not move, nor does the point in front of it.
            let middle = [0, 1].map(|k| (nodes[i].at[k] + nodes[j].at[k]) / 2.0);
            let front = match i {
                0 => [0.0, -wall],
                1 => [far, self.offset],
                2 => [0.0, wall],
                _ => [-far, self.offset],
            };
            let center = [nodes.len(), nodes.len() + 1];
            nodes.extend([on(middle), off(front)]);
            let mut inner = Vec::new();
            for corner in [i, j] {
                let half = [0, 1].map(|k| nodes[corner].at[k] - middle[k]);
                let mut last = center;
                let mut edge = vec![center[0]];
                for cut in &cuts[1..] {
                    let place = |from: Point| [0, 1].map(|k| from[k] + cut * half[k]);
                    let next = [nodes.len(), nodes.len() + 1];
                    nodes.extend([on(place(middle)), off(place(front))]);
                    strip(&mut pieces, &mut fixed, last, next);
                    edge.push(next[0]);
                    last = next;
                }
                strip(&mut pieces, &mut fixed, last, [corner, corner + 4]);
                inner.push(edge);
            }
            // From the first corner to the second one, with the middle once.
            loaded.extend(inner[0].iter().rev());
            loaded.extend(&inner[1][1..]);
        }
        if across > 0.0 && along > 0.0 {
            pieces.push(loaded);
        }
        merge(&nodes, &mut pieces);
        Mechanism {
            nodes,
            pieces,
            fixed,
        }
    }
}

/// Two triangles between a side of the rectangle and the hinge in front of it. Each end is a
/// point of that side and one of the hinge.
fn strip(
    pieces: &mut Vec<Vec<usize>>,
    fixed: &mut Vec<[usize; 2]>,
    from: [usize; 2],
    to: [usize; 2],
) {
    pieces.push(vec![from[0], to[0], from[1]]);
    pieces.push(vec![to[0], to[1], from[1]]);
    fixed.push([from[1], to[1]]);
}

/// Gives one number to the corners that a rectangle without width or length repeats.
fn merge(nodes: &[Node], pieces: &mut [Vec<usize>]) {
    for piece in pieces {
        for i in piece.iter_mut() {
            if let Some(first) = nodes.iter().position(|n| n.at == nodes[*i].at) {
                *i = first;
            }
        }
        piece.dedup();
    }
}
