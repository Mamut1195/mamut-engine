//! The worst pairs of tension and moment among those of all the points.
use super::Point;

/// Pairs that no other one exceeds in both values: what resists them resists the rest, because
/// more tension and more moment are always worse.
#[derive(Default)]
pub(super) struct Front<'a>(Vec<Pair<'a>>);

/// Per unit width.
#[derive(Clone, Copy)]
pub(super) struct Pair<'a> {
    pub tension: f64,
    pub moment: f64,
    pub point: Point<'a>,
}

impl<'a> Front<'a> {
    pub fn add(&mut self, pair: Pair<'a>) {
        // From the largest tension to the smallest, and so from the smallest moment.
        let at = self.0.partition_point(|p| p.tension > pair.tension);
        let covers = |p: &Pair<'_>| p.tension >= pair.tension && p.moment >= pair.moment;
        // Those before have more tension, and the nearest one the most moment of them.
        let before = at.checked_sub(1).map(|i| &self.0[i]);
        if before.is_some_and(covers) || self.0.get(at).is_some_and(covers) {
            return;
        }
        let covered = self.0[at..].partition_point(|p| p.moment <= pair.moment);
        self.0.splice(at..at + covered, [pair]);
    }

    pub fn pairs(&self) -> &[Pair<'a>] {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_keeps_only_what_nothing_exceeds() {
        let point = Point::default();
        let mut front = Front::default();
        for (tension, moment) in [
            (1.0, 5.0),
            (3.0, 2.0),
            (1.0, 4.0),
            (2.0, 2.0),
            (0.0, 6.0),
            (2.0, 5.0),
            (2.0, 5.0),
            (3.0, 2.5),
        ] {
            front.add(Pair {
                tension,
                moment,
                point,
            });
        }
        let left: Vec<_> = front
            .pairs()
            .iter()
            .map(|p| (p.tension, p.moment))
            .collect();
        assert_eq!(left, [(3.0, 2.5), (2.0, 5.0), (0.0, 6.0)]);
    }
}
