//! What `nonlinear` of `timeHistory` gives of each instant besides the motion.
use super::*;
use crate::vibration::instants::{EnergyGroup, HingeEnd, Histories};
use engine_analysis::dynamics::energy_groups;

const HINGE: &[&str] = &[
    "plastic_rotation",
    "moment",
    "axial_force",
    "traveled",
    "usage",
];
const ISOLATOR: &[&str] = &["displacement", "force", "axial_force", "elongation"];
const STORY: &[&str] = &["drift_x", "drift_y"];

/// Where the state of something is in a case.
enum Place {
    Hinge(u32, HingeEnd),
    Isolator(u32),
    /// By position.
    Story(usize),
}

impl Place {
    /// Its values in a case, in the order of its columns.
    fn read(&self, case: &Value) -> Vec<Value> {
        let member = |id: u32| {
            let members = case["members"].as_array().map_or(&[][..], Vec::as_slice);
            let found = members.binary_search_by_key(&Some(u64::from(id)), |m| m["id"].as_u64());
            found.map_or(&Value::Null, |i| &members[i])
        };
        let all = |state: &Value, names: &[&str]| names.iter().map(|n| state[*n].clone()).collect();
        match self {
            Self::Hinge(id, end) => {
                let at = if *end == HingeEnd::I { 0.0 } else { 1.0 };
                let mut hinges = member(*id)["hinges"].as_array().into_iter().flatten();
                let own = hinges.find(|h| h["position"].as_f64() == Some(at));
                all(own.unwrap_or(&Value::Null), HINGE)
            }
            Self::Isolator(id) => all(&member(*id)["isolator"], ISOLATOR),
            Self::Story(i) => {
                let story = &case["stories"][*i];
                let drifts = STORY.iter().map(|name| {
                    let [max, min] = ["max", "min"].map(|side| &story[*name][side]["value"]);
                    let size = |v: &Value| v.as_f64().unwrap_or(0.0).abs();
                    if size(min) > size(max) { min } else { max }.clone()
                });
                drifts.collect()
            }
        }
    }
}

/// Columns of something whose state is written in time.
struct Item {
    place: Place,
    names: &'static [&'static str],
    columns: Vec<Vec<Value>>,
    /// Of a hinge, the first instant where it has turned.
    first_turn: Option<usize>,
}

impl Item {
    fn new(place: Place, names: &'static [&'static str]) -> Self {
        Self {
            place,
            names,
            columns: vec![vec![]; names.len()],
            first_turn: None,
        }
    }

    /// Its columns beside what it is. A story without vertical lines has none.
    fn written(self, mut identity: Value) -> Value {
        for (name, column) in self.names.iter().zip(self.columns) {
            if !column.iter().all(Value::is_null) {
                identity[*name] = Value::Array(column);
            }
        }
        if let Some(index) = self.first_turn {
            identity["first_turn"] = json!(index);
        }
        identity
    }
}

/// The states asked for, one of each `every` instants and the last one.
pub(super) struct States {
    every: usize,
    index: Vec<usize>,
    items: Vec<Item>,
    /// The last instant, if it is not written yet.
    last: Option<(usize, Vec<Vec<Value>>)>,
}

impl States {
    pub fn new(asked: &Histories, e: &input::Execution) -> Self {
        let hinges = asked.hinges.iter();
        let hinges = hinges.map(|Object(h)| Item::new(Place::Hinge(h.member, h.end), HINGE));
        let isolators = asked.isolators.iter();
        let isolators = isolators.map(|id| Item::new(Place::Isolator(*id), ISOLATOR));
        let stories = if asked.stories {
            e.stories.stories.len()
        } else {
            0
        };
        let stories = (0..stories).map(|i| Item::new(Place::Story(i), STORY));
        Self {
            every: asked.every,
            index: vec![],
            items: hinges.chain(isolators).chain(stories).collect(),
            last: None,
        }
    }

    pub fn see(&mut self, index: usize, case: &Value) {
        let rows: Vec<_> = self.items.iter().map(|i| i.place.read(case)).collect();
        let traveled = HINGE.iter().position(|name| *name == "traveled");
        for (item, row) in self.items.iter_mut().zip(&rows) {
            let turned = matches!(item.place, Place::Hinge(..))
                && traveled.and_then(|at| row[at].as_f64()) > Some(0.0);
            if turned && item.first_turn.is_none() {
                item.first_turn = Some(index);
            }
        }
        self.last = Some((index, rows));
        if index % self.every == 0 {
            self.write();
        }
    }

    fn write(&mut self) {
        let Some((index, rows)) = self.last.take() else {
            return;
        };
        self.index.push(index);
        for (item, row) in self.items.iter_mut().zip(rows) {
            for (column, value) in item.columns.iter_mut().zip(row) {
                column.push(value);
            }
        }
    }

    pub fn finish(mut self, e: &input::Execution) -> Value {
        self.write();
        let [mut hinges, mut isolators, mut stories] = [const { Vec::new() }; 3];
        for item in self.items {
            match item.place {
                Place::Hinge(member, end) => {
                    hinges.push(item.written(json!({"member": member, "end": end})));
                }
                Place::Isolator(id) => isolators.push(item.written(json!({"id": id}))),
                Place::Story(i) => {
                    let id = &e.stories.stories[i].id;
                    stories.push(item.written(json!({"id": id})));
                }
            }
        }
        with_arrays(
            json!({"index": self.index}),
            [
                ("hinges", hinges),
                ("isolators", isolators),
                ("stories", stories),
            ],
        )
    }
}

/// The groups by the positions and matrices of what they have. `dampers` has every id, and
/// `contributions` what is linear.
pub(super) fn groups(
    asked: &[Object<EnergyGroup>],
    site: &Site<'_>,
    parts: &[Object<PartDamping>],
    dampers: &[&str],
    contributions: &[ElementContribution],
) -> EResult<Vec<energy_groups::EnergyGroup>> {
    // Whether it is a shell, its id, and its stiffness: the members and then the shells.
    let members = site.members.iter().filter(|m| assembled(m));
    let members = members.map(|m| (false, m.id.0));
    let shells = site.shells.iter().map(|s| (true, s.id().0));
    let linear: Vec<_> = members.chain(shells).zip(contributions).collect();
    // The variable ones in the order of the system.
    let members = site.members.iter().filter(|m| m.variable);
    let mut variable: Vec<_> = members.map(|m| (false, m.id.0)).collect();
    for shell in site.shells {
        variable.extend(shell.variable_parts().iter().map(|_| (true, shell.id().0)));
    }
    let build = |Object(group): &Object<EnergyGroup>| {
        let own = |(shell, id): &(bool, u32)| {
            if *shell {
                &group.shells
            } else {
                &group.members
            }
            .contains(id)
        };
        let positions = variable.iter().enumerate().filter(|(_, part)| own(part));
        let stiffness = linear.iter().filter(|(part, _)| own(part));
        let named = dampers.iter().enumerate();
        let named = named.filter(|(_, id)| group.dampers.iter().any(|d| d == *id));
        Ok(energy_groups::EnergyGroup {
            elements: positions.map(|(i, _)| i).collect(),
            stiffness: stiffness
                .map(|(_, c)| DampingBlock {
                    location: c.location.clone(),
                    matrix: c.stiffness.clone(),
                })
                .collect(),
            damping: site.damping(None, &[], &group.damping(parts))?.0.blocks,
            dampers: named.map(|(i, _)| i).collect(),
        })
    };
    asked.iter().map(build).collect()
}
