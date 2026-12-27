//! Stem made of rectangular courses: masonry, blocks or gabions.
use super::shape::Body;
use super::{rectangle, Wall};
use crate::earth_pressure::{invalid, not_negative, positive, DEPTH_TOLERANCE};
use crate::footing::Point;
use engine_core::{EResult, Real};

/// Rectangle of a stem, lying whole on the one below.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Course {
    /// Height, m.
    pub height: Real,
    /// Thickness of the wall there, m.
    pub width: Real,
    /// From the front face of the course below to its own, toward the heel, m, not negative; 0 in
    /// the first one, whose front face is at the end of the toe.
    pub setback: Real,
    /// Of the course with its voids, N/m³.
    pub unit_weight: Real,
}

/// Checks the courses of a wall, and that its stem is as high as they are.
pub(super) fn check(wall: &Wall) -> EResult<()> {
    let Some(first) = wall.courses.first() else {
        return Ok(());
    };
    let mut total = 0.0;
    let mut below = [0.0, first.width];
    for course in &wall.courses {
        total += positive(course.height, "height of a course (m)")?;
        positive(course.width, "width of a course (m)")?;
        positive(course.unit_weight, "unit weight of a course (N/m³)")?;
        let front = below[0] + not_negative(course.setback, "setback of a course (m)")?;
        let back = front + course.width;
        if back > below[1] + DEPTH_TOLERANCE * first.width {
            return Err(invalid(
                "Retaining wall: a course must lie whole on the one below; make it narrower or \
                 give it less setback.",
            ));
        }
        below = [front, back];
    }
    if first.setback != 0.0 {
        return Err(invalid(
            "Retaining wall: the first course has no setback; make the toe longer.",
        ));
    }
    let stem = &wall.stem;
    if (stem.height - total).abs() > DEPTH_TOLERANCE * total
        || stem.front_batter != 0.0
        || stem.back_batter != 0.0
    {
        return Err(invalid(
            "Retaining wall: with courses, the stem has their height and no batter.",
        ));
    }
    Ok(())
}

impl Wall {
    /// Each course with the height of its bottom above the base and its faces.
    fn placed(&self) -> impl Iterator<Item = (&Course, Real, [Real; 2])> {
        self.courses
            .iter()
            .scan((0.0, self.toe), |(bottom, front), course| {
                let from = *bottom;
                *bottom += course.height;
                *front += course.setback;
                Some((course, from, [*front, *front + course.width]))
            })
    }

    /// Faces of the course just under a height above the base, or at the base; `None` without
    /// courses.
    pub(super) fn course_under(&self, height: Real) -> Option<[Real; 2]> {
        let near = DEPTH_TOLERANCE * self.stem.height;
        let last = self
            .placed()
            .take_while(|(_, from, _)| *from == 0.0 || *from < height - near)
            .last();
        last.map(|(_, _, faces)| faces)
    }

    /// Faces of the course just over a height above the base, or at the top.
    pub(super) fn course_over(&self, height: Real) -> Option<[Real; 2]> {
        let near = DEPTH_TOLERANCE * self.stem.height;
        let last = self
            .placed()
            .take_while(|(_, from, _)| *from <= height + near)
            .last();
        last.map(|(_, _, faces)| faces)
    }

    pub(super) fn course_bodies(&self) -> Vec<Body> {
        let body = |(course, from, [front, back]): (&Course, Real, [Real; 2])| {
            let y = self.base_thickness + from;
            Body {
                shape: rectangle(front, back, y, y + course.height),
                unit_weight: course.unit_weight,
            }
        };
        self.placed().map(body).collect()
    }

    /// Columns up to a level that hold the soil behind the courses, one over the heel and one over
    /// each step; `None` without courses. The surface of the soil cuts them.
    pub(super) fn steps_behind(&self, level: Real) -> Option<Vec<Vec<Point>>> {
        let mut right = self.width();
        self.columns(level, |[_, back]| {
            let column = [back, right];
            right = back;
            column
        })
    }

    /// The same in front of them, up to a height above the base.
    pub(super) fn steps_in_front(&self, height: Real) -> Option<Vec<Vec<Point>>> {
        let mut left = 0.0;
        self.columns(self.base_thickness + height, |[front, _]| {
            let column = [left, front];
            left = front;
            column
        })
    }

    fn columns(
        &self,
        level: Real,
        mut sides: impl FnMut([Real; 2]) -> [Real; 2],
    ) -> Option<Vec<Vec<Point>>> {
        if self.courses.is_empty() {
            return None;
        }
        let mut found = Vec::new();
        for (_, from, faces) in self.placed() {
            let [left, right] = sides(faces);
            let y = self.base_thickness + from;
            if right > left && level > y {
                found.push(rectangle(left, right, y, level));
            }
        }
        Some(found)
    }
}
