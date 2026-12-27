//! Writes in the rows where their forces came from, and brings what governs back to the pieces
//! that sent them.
use super::*;

pub(super) fn settle(options: &Options, found: &mut Map<String, Value>) {
    // A hinge sends before the splice that it loads, so that one ends first.
    for sent in options.sent.receipts.iter().rev() {
        let Some(taker) = piece(found, sent.to_list, &sent.to) else {
            continue;
        };
        let row = &mut taker["actions"][sent.to_row];
        row["piece"] = json!(sent.from);
        row["part"] = sent.part.clone();
        if let Some(left) = &sent.left_out {
            row["left_out"] =
                json!({"axial": left.axial, "shear": left.shear, "moment": left.moment});
        }
        let Some(mut limit) = row.get("governing").cloned() else {
            continue;
        };
        // What governs the other piece can be in one of its own groups.
        if limit.get("piece").is_none() {
            limit["piece"] = json!(sent.to);
        }
        if let Some(giver) = piece(found, sent.list, &sent.from) {
            worsen(&mut giver["actions"][sent.row], &limit);
            worsen(giver, &limit);
        }
    }
}

fn piece<'a>(found: &'a mut Map<String, Value>, list: &str, id: &str) -> Option<&'a mut Value> {
    let pieces = found.get_mut(list)?.as_array_mut()?;
    pieces.iter_mut().find(|p| p["id"] == id)
}

fn worsen(place: &mut Value, limit: &Value) {
    let used = |limit: &Value| limit["utilization"].as_f64().unwrap_or(0.0);
    if place
        .get("governing")
        .is_none_or(|old| used(limit) > used(old))
    {
        place["governing"] = limit.clone();
    }
}
