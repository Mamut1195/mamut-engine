//! Several spans between two dead ends, on suspension strings that swing.
//!
//! Each string is a rigid bar hinged at its tower, with half of its weight and of its wind at
//! the clamp. The conductor does not slip in the clamps, so each span keeps its own unstressed
//! length, and the tensions differ as much as the strings lean. Nothing is supposed about the
//! size of the swing: it also solves a broken conductor, ice in only some spans, and angles.
use super::span::{hung, HungSpan};
use super::{ruling_span, Conductor, Span, Weather};
use crate::bar::Bar;
use crate::equilibrium::{follow_loads, Newton};
use crate::network::{Member, Network, Node, Part};
use crate::vector::{add, finite_vector, scale, sub, Vector};
use crate::{finite, invalid, not_negative, positive};
use engine_core::math;
use engine_core::{EResult, Real};
use engine_linalg::LinAlgBackend;

/// Axial stiffness of a string over that of the conductor. A string stretches about 1e-5 of its
/// length, and the system keeps its digits.
const RIGID: Real = 1e2;

/// Suspension string, hinged at the tower.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InsulatorString {
    /// From the hinge to the clamp of the conductor, m.
    pub length: Real,
    /// Weight, N.
    pub weight: Real,
    /// Area on which the pressure of the wind acts, m², with its drag relative to that of the
    /// conductor.
    pub wind_area: Real,
}

/// Greatest tension that a conductor may have in some weather, N.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TensionLimit {
    /// Its horizontal component.
    Horizontal(Real),
    /// At the support where it is greatest.
    Support(Real),
}

/// Conductor strung over several towers.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    conductor: Conductor,
    clamps: Vec<Vector>,
    strings: Vec<InsulatorString>,
    unstressed_lengths: Vec<Real>,
}

/// One suspension string in equilibrium.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StringState {
    /// Position of the clamp, m.
    pub clamp: [Real; 3],
    /// Angle from the vertical, rad.
    pub swing: Real,
    /// Force on the tower at the hinge, N.
    pub force_on_tower: [Real; 3],
}

/// Section in some weather.
#[derive(Clone, Debug, PartialEq)]
pub struct SectionState {
    /// Conductor of each span; `None` where it is broken.
    pub spans: Vec<Option<HungSpan>>,
    /// Strings, in order.
    pub strings: Vec<StringState>,
}

/// Horizontal unit vector from one clamp to the next, and the one to its left.
fn directions(from: Vector, to: Vector) -> EResult<[Vector; 2]> {
    let d = sub(to, from);
    let length = positive(
        math::hypot(d[0], d[1]),
        "Horizontal distance between two clamps (m)",
    )?;
    let along = [d[0] / length, d[1] / length, 0.0];
    Ok([along, [-along[1], along[0], 0.0]])
}

/// Horizontal length and rise between each clamp and the next.
fn spans(clamps: &[Vector]) -> EResult<Vec<Span>> {
    let mut out = Vec::new();
    for pair in clamps.windows(2) {
        let [a, b] = [pair[0], pair[1]];
        out.push(Span {
            length: positive(
                math::hypot(b[0] - a[0], b[1] - a[1]),
                "Horizontal distance between two clamps (m)",
            )?,
            rise: b[2] - a[2],
        });
    }
    Ok(out)
}

/// Level ruling span.
fn ruling(spans: &[Span]) -> EResult<Span> {
    let lengths: Vec<Real> = spans.iter().map(|s| s.length).collect();
    Ok(Span {
        length: ruling_span(&lengths)?,
        rise: 0.0,
    })
}

impl Section {
    /// Strings the conductor with the same horizontal `tension` N in every span and clips it to
    /// the `strings` while they are plumb.
    ///
    /// `clamps` are the points of the conductor at every tower, m, with `z` up: the first and the
    /// last are the dead ends, and each one between them hangs from a string. At a tower where
    /// the line turns, the string leans once it is clipped; [`Self::hang`] tells how much.
    pub fn string(
        conductor: Conductor,
        weather: &Weather,
        tension: Real,
        clamps: Vec<[Real; 3]>,
        strings: Vec<InsulatorString>,
    ) -> EResult<Self> {
        if clamps.len() < 2 || strings.len() + 2 != clamps.len() {
            return Err(invalid(
                "Section: give at least two clamps, and a string for each one that is not an end.",
            ));
        }
        for string in &strings {
            positive(string.length, "Length of a string (m)")?;
            not_negative(string.weight, "Weight of a string (N)")?;
            not_negative(string.wind_area, "Wind area of a string (m²)")?;
        }
        let mut unstressed_lengths = Vec::with_capacity(clamps.len() - 1);
        for pair in clamps.windows(2) {
            finite_vector(pair[0], "Position of a clamp (m)")?;
            finite_vector(pair[1], "Position of a clamp (m)")?;
            let axes = directions(pair[0], pair[1])?;
            let chord = sub(pair[1], pair[0]);
            unstressed_lengths.push(conductor.length_for(chord, weather, axes, tension)?);
        }
        Ok(Self {
            conductor,
            clamps,
            strings,
            unstressed_lengths,
        })
    }

    /// Strings the conductor in `weather` as tight as every limit allows, each in its own weather.
    /// Returns the section, the horizontal tension with which it was strung, N, and the index of
    /// the limit that governs.
    ///
    /// The limits are met in the ruling span, supposing the same horizontal tension in all the
    /// spans; exactly if there is only one span. [`Self::hang`] gives the tensions that result.
    pub fn string_to_limits(
        conductor: Conductor,
        weather: &Weather,
        limits: &[(Weather, TensionLimit)],
        clamps: Vec<[Real; 3]>,
        strings: Vec<InsulatorString>,
    ) -> EResult<(Self, Real, usize)> {
        let spans = spans(&clamps)?;
        let ruling = match spans.as_slice() {
            [one] => *one,
            _ => ruling(&spans)?,
        };
        let mut longest: Option<(super::StrungSpan, usize)> = None;
        for (i, (weather, limit)) in limits.iter().enumerate() {
            let tension = match *limit {
                TensionLimit::Horizontal(tension) => tension,
                TensionLimit::Support(tension) => {
                    let mut least = Real::INFINITY;
                    for span in &spans {
                        let strung = span.string_to_support_tension(conductor, weather, tension)?;
                        least = least.min(strung.hang(weather)?.tension);
                    }
                    least
                }
            };
            let strung = ruling.string(conductor, weather, tension)?;
            if longest.is_none_or(|(l, _)| strung.unstressed_length() > l.unstressed_length()) {
                longest = Some((strung, i));
            }
        }
        let (strung, governs) =
            longest.ok_or_else(|| invalid("Section: give at least one limit of tension."))?;
        let tension = strung.hang(weather)?.tension;
        let section = Self::string(conductor, weather, tension, clamps, strings)?;
        Ok((section, tension, governs))
    }

    /// Ruling span of the section, m; see [`ruling_span`].
    pub fn ruling_span(&self) -> EResult<Real> {
        Ok(ruling(&spans(&self.clamps)?)?.length)
    }

    /// Length of the conductor of each span without force, at temperature zero, and before any
    /// permanent elongation, m.
    pub fn unstressed_lengths(&self) -> &[Real] {
        &self.unstressed_lengths
    }

    /// Equilibrium with a weather for each span; `None` where the conductor is broken.
    ///
    /// The wind of each span blows across it, and each string takes half of that of each span
    /// beside it.
    /// Goes from the plumb strings to the stable state that the energy descends to.
    pub fn hang<B: LinAlgBackend>(
        &self,
        backend: &mut B,
        weather: &[Option<Weather>],
    ) -> EResult<SectionState> {
        let spans = self.unstressed_lengths.len();
        if weather.len() != spans {
            return Err(invalid(
                "Section: give a weather, or none if broken, for each span.",
            ));
        }
        let mut nodes: Vec<Node> = self.clamps.iter().map(|p| Node::free(*p)).collect();
        nodes[0].fixed = [true; 3];
        nodes[spans].fixed = [true; 3];
        let mut members = Vec::new();
        let mut halves = Vec::with_capacity(self.strings.len());
        for (i, string) in self.strings.iter().enumerate() {
            let clamp = i + 1;
            let mut load = [0.0, 0.0, -string.weight / 2.0];
            for span in [i, i + 1] {
                if let Some(weather) = &weather[span] {
                    let [_, left] = directions(self.clamps[span], self.clamps[span + 1])?;
                    let pressure = finite(weather.wind_pressure, "Pressure of the wind (Pa)")?;
                    // Half of the string, and the mean of two spans.
                    load = add(load, scale(left, pressure * string.wind_area / 4.0));
                }
            }
            nodes[clamp].constant_load = load;
            halves.push(load);
            nodes.push(Node::support(add(
                self.clamps[clamp],
                [0.0, 0.0, string.length],
            )));
            let bar = Bar::new(string.length, RIGID * self.conductor.ea)?;
            members.push(Member::new([nodes.len() - 1, clamp], Part::Bar(bar)));
        }
        let mut cables = vec![None; spans];
        for (i, weather) in weather.iter().enumerate() {
            let Some(weather) = weather else { continue };
            let [_, left] = directions(self.clamps[i], self.clamps[i + 1])?;
            let cable = self
                .conductor
                .cable(self.unstressed_lengths[i], weather, left)?;
            cables[i] = Some(cable);
            members.push(Member::new([i, i + 1], Part::Cable(cable)));
        }
        let mut moved = vec![[0.0; 3]; nodes.len()];
        let mut forces = Vec::new();
        if !self.strings.is_empty() {
            let network = Network::new(nodes, members)?;
            let start = vec![0.0; 3 * self.strings.len()];
            let options = Newton {
                max_iterations: 200,
                ..Newton::default()
            };
            let path = follow_loads(&network, backend, &start, &[0.0], &options)?;
            let free = &path.points[0].displacements;
            moved = network.displacements(free)?;
            forces = network.forces(free, 0.0)?;
        }
        let at = |i: usize| add(self.clamps[i], moved[i]);
        let mut states = Vec::with_capacity(spans);
        for (i, cable) in cables.iter().enumerate() {
            states.push(match cable {
                Some(cable) => {
                    let [along, _] = directions(at(i), at(i + 1))?;
                    Some(hung(cable.hang(sub(at(i + 1), at(i)))?, along)?)
                }
                None => None,
            });
        }
        let mut strings = Vec::with_capacity(self.strings.len());
        for (i, string) in self.strings.iter().enumerate() {
            let clamp = at(i + 1);
            let hinge = add(self.clamps[i + 1], [0.0, 0.0, string.length]);
            let hang = sub(clamp, hinge);
            strings.push(StringState {
                clamp,
                swing: math::atan2(math::hypot(hang[0], hang[1]), -hang[2]),
                // The other half of the string hangs from the tower.
                force_on_tower: add(forces[i].tensions[0], halves[i]),
            });
        }
        Ok(SectionState {
            spans: states,
            strings,
        })
    }
}
