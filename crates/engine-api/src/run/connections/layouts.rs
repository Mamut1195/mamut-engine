//! Sizes of layouts, which no action changes.
use super::*;

pub(super) fn execute(
    options: &Options,
    found: &mut Map<String, Value>,
    cancel: &CancelToken,
) -> Result<(), Failure> {
    let mut list = Vec::new();
    for Object(own) in &options.layouts {
        cancel.check()?;
        let sizes = own.sizes(options);
        let sizes = sizes.map_err(within(format!("layout {}", own.id)))?;
        let mut unmet: Vec<&str> = Vec::new();
        let mut rows = Vec::with_capacity(sizes.len());
        for size in &sizes {
            let mut row = json!({"size": size.name, "value": size.value});
            if let Some((limit, meets)) = size.limit.zip(size.meets()) {
                row["limit"] = json!(limit);
                row["meets"] = json!(meets);
                if !meets && !unmet.contains(&size.name) {
                    unmet.push(size.name);
                }
            }
            for (key, places) in [("bolts", &size.bolts), ("welds", &size.welds)] {
                if !places.is_empty() {
                    row[key] = json!(places);
                }
            }
            if let Some(edge) = size.edge {
                row["edge"] = json!(edge);
            }
            rows.push(row);
        }
        let mut piece = json!({"id": own.id, "sizes": rows});
        if !unmet.is_empty() {
            piece["unmet"] = json!(unmet);
        }
        list.push(piece);
    }
    found.insert("layouts".into(), json!(list));
    Ok(())
}
