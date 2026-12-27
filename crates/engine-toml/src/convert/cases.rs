// SPDX-License-Identifier: AGPL-3.0-only

//! Load cases and their combinations.

use super::analysis::lists;
use super::*;

const LOAD_PAIRS: [(&str, &str); 6] = [
    ("Fx", "Ux"),
    ("Fy", "Uy"),
    ("Fz", "Uz"),
    ("Mx", "Rx"),
    ("My", "Ry"),
    ("Mz", "Rz"),
];

pub(super) struct ParsedCases {
    pub(super) bodies: Vec<Json>,
    pub(super) names: BTreeSet<String>,
}

pub(super) fn parse_cases(
    items: Option<&Vec<Toml>>,
    nodes: &[NodeRec],
    members: &[MemberRec],
    shells: &[shells::ShellRec],
) -> Result<ParsedCases, Failure> {
    let Some(items) = items else {
        return Ok(ParsedCases {
            bodies: Vec::new(),
            names: BTreeSet::new(),
        });
    };
    if items.len() > MAX_CASES {
        return Err(Failure::validation(
            Some("/cases".to_string()),
            "A schema limit was exceeded.",
        ));
    }
    let node_ids = node_id_set(nodes);
    let member_ids: BTreeSet<u64> = members.iter().map(|member| member.id).collect();
    let shell_ids: BTreeSet<u64> = shells.iter().map(|shell| shell.id).collect();
    let mut bodies = Vec::with_capacity(items.len());
    let all: BTreeSet<String> = items
        .iter()
        .filter_map(|item| Some(item.get("name")?.as_str()?.to_string()))
        .collect();
    let mut names = BTreeSet::new();
    let mut load_count = 0usize;
    for (index, item) in items.iter().enumerate() {
        let pointer = format!("/cases/{index}");
        let table = as_table(item, &pointer)?;
        reject_toml_keys(table, &CASE_KEYS, &pointer)?;
        let name = required_text(table, "name", &pointer)?;
        if !names.insert(name.clone()) {
            return Err(Failure::validation(
                Some(pointer),
                "An identifier is duplicated.",
            ));
        }
        let loads = parse_loads(
            array_at(table, "loads", &format!("{pointer}/loads"))?,
            &pointer,
            &node_ids,
        )?;
        let member_loads = parse_member_loads(
            array_at(table, "member_loads", &format!("{pointer}/member_loads"))?,
            &pointer,
            &member_ids,
        )?;
        let mut span_loads = Vec::with_capacity(SPAN_LOADS.len());
        for kind in &SPAN_LOADS {
            let items = array_at(table, kind.key, &format!("{pointer}/{}", kind.key))?;
            let items = parse_span_loads(kind, items, &pointer, &member_ids)?;
            load_count = load_count.saturating_add(items.len());
            span_loads.push((kind.key, items));
        }
        let temperature_loads = parse_temperature_loads(
            array_at(
                table,
                "temperature_loads",
                &format!("{pointer}/temperature_loads"),
            )?,
            &pointer,
            &member_ids,
        )?;
        let surface_loads = shells::parse_loads(
            array_at(table, "surface_loads", &format!("{pointer}/surface_loads"))?,
            &pointer,
            &shell_ids,
        )?;
        let pressure_loads = areas::parse(
            &areas::PRESSURE,
            array_at(
                table,
                "pressure_loads",
                &format!("{pointer}/pressure_loads"),
            )?,
            &pointer,
            &shell_ids,
        )?;
        let area_loads = areas::parse(
            &areas::AREA,
            array_at(table, "area_loads", &format!("{pointer}/area_loads"))?,
            &pointer,
            &node_ids,
        )?;
        let mut case_lists = Vec::with_capacity(lists::CASE_LISTS.len());
        for list in &lists::CASE_LISTS {
            let items = list.parse(table, &pointer)?;
            load_count = load_count.saturating_add(items.len());
            case_lists.push((list.key, items));
        }
        load_count = load_count
            .saturating_add(loads.len())
            .saturating_add(member_loads.len())
            .saturating_add(temperature_loads.len())
            .saturating_add(surface_loads.len())
            .saturating_add(pressure_loads.len())
            .saturating_add(area_loads.len());
        if load_count > MAX_LOADS {
            return Err(Failure::validation(
                Some(pointer),
                "A schema limit was exceeded.",
            ));
        }
        let mut body = json!({"name": name, "loads": loads});
        if let Some(gravity) = table.get("self_weight") {
            body["self_weight"] = expect_vec3(gravity, &format!("{pointer}/self_weight"))?;
        }
        if let Some(load) = seismic::parse(table, &pointer, &all)? {
            body[seismic::KEY] = load;
        }
        if !member_loads.is_empty() {
            body["member_loads"] = Json::Array(member_loads);
        }
        for (key, items) in span_loads {
            if !items.is_empty() {
                body[key] = Json::Array(items);
            }
        }
        if !temperature_loads.is_empty() {
            body["temperature_loads"] = Json::Array(temperature_loads);
        }
        if !surface_loads.is_empty() {
            body["surface_loads"] = Json::Array(surface_loads);
        }
        for (key, items) in [
            ("pressure_loads", pressure_loads),
            ("area_loads", area_loads),
        ]
        .into_iter()
        .chain(case_lists)
        {
            if !items.is_empty() {
                body[key] = Json::Array(items);
            }
        }
        bodies.push(body);
    }
    Ok(ParsedCases { bodies, names })
}

fn parse_loads(
    items: Option<&Vec<Toml>>,
    parent: &str,
    node_ids: &BTreeSet<u64>,
) -> Result<Vec<Json>, Failure> {
    let Some(items) = items else {
        return Ok(Vec::new());
    };
    let mut loads = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let pointer = format!("{parent}/loads/{index}");
        let table = as_table(item, &pointer)?;
        reject_toml_keys(
            table,
            &["node", "Fx", "Fy", "Fz", "Mx", "My", "Mz"],
            &pointer,
        )?;
        let node = required_u32(table, "node", &pointer)?;
        if !node_ids.contains(&node) {
            return Err(Failure::validation(
                Some(pointer),
                "A reference does not exist.",
            ));
        }
        let values = toml_components(table, &LOAD_PAIRS, &pointer)?;
        loads.push(json!({"node": node, "values": values}));
    }
    Ok(loads)
}

const CASE_KEYS: [&str; 15] = [
    "name",
    "self_weight",
    seismic::KEY,
    "loads",
    "member_loads",
    "member_trapezoidal_loads",
    "member_point_loads",
    "temperature_loads",
    "surface_loads",
    "pressure_loads",
    "area_loads",
    "shell_temperatures",
    "varying_loads",
    "edge_loads",
    "prescribed",
];

/// Collection, required numbers, and vectors that default to zero.
struct SpanLoads {
    key: &'static str,
    numbers: &'static [&'static str],
    vectors: [&'static str; 2],
}

impl SpanLoads {
    fn fields(&self) -> Vec<&'static str> {
        [&["member"], self.numbers, &self.vectors].concat()
    }
}

const SPAN_LOADS: [SpanLoads; 2] = [
    SpanLoads {
        key: "member_trapezoidal_loads",
        numbers: &["start", "end"],
        vectors: ["force_per_length_start", "force_per_length_end"],
    },
    SpanLoads {
        key: "member_point_loads",
        numbers: &["position"],
        vectors: ["force", "moment"],
    },
];

fn parse_span_loads(
    kind: &SpanLoads,
    items: Option<&Vec<Toml>>,
    parent: &str,
    member_ids: &BTreeSet<u64>,
) -> Result<Vec<Json>, Failure> {
    let items = items.map(Vec::as_slice).unwrap_or_default();
    let mut loads = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let pointer = format!("{parent}/{}/{index}", kind.key);
        let table = as_table(item, &pointer)?;
        reject_toml_keys(table, &kind.fields(), &pointer)?;
        let member = required_u32(table, "member", &pointer)?;
        if !member_ids.contains(&member) {
            return Err(Failure::validation(
                Some(pointer),
                "A reference does not exist.",
            ));
        }
        let mut load = json!({"member": member});
        for &key in kind.numbers {
            load[key] = json_scalar(required_scalar(table, key, &pointer)?)?;
        }
        for key in kind.vectors {
            load[key] = optional_vec3(table, key, &pointer)?;
        }
        loads.push(load);
    }
    Ok(loads)
}

fn write_span_loads(
    out: &mut Out,
    kind: &SpanLoads,
    items: &[Json],
    parent: &str,
    member_ids: &BTreeSet<u64>,
) -> Result<(), Failure> {
    for (index, load) in items.iter().enumerate() {
        let pointer = format!("{parent}/{}/{index}", kind.key);
        let load = as_object(load, &pointer)?;
        reject_json_keys(load, &kind.fields(), &pointer)?;
        let member = json_u32_field(load, "member", &pointer)?;
        if !member_ids.contains(&member) {
            return Err(Failure::validation(
                Some(pointer),
                "A reference does not exist.",
            ));
        }
        let field = |key: &str| {
            load.get(key).ok_or_else(|| {
                Failure::validation(Some(pointer.clone()), "A required field is missing.")
            })
        };
        out.header(&format!("[[cases.{}]]", kind.key));
        out.entry("member", &member.to_string());
        for &key in kind.numbers {
            out.entry(key, &format_f64(json_f64(field(key)?)?)?);
        }
        for key in kind.vectors {
            let vector = json_vec3(field(key)?, &pointer)?;
            if !is_zero_vec(vector) {
                out.entry(key, &format_vec3_text(vector)?);
            }
        }
    }
    Ok(())
}

fn parse_member_loads(
    items: Option<&Vec<Toml>>,
    parent: &str,
    member_ids: &BTreeSet<u64>,
) -> Result<Vec<Json>, Failure> {
    let Some(items) = items else {
        return Ok(Vec::new());
    };
    let mut loads = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let pointer = format!("{parent}/member_loads/{index}");
        let table = as_table(item, &pointer)?;
        reject_toml_keys(
            table,
            &["member", "force_per_length", "moment_per_length"],
            &pointer,
        )?;
        let member = required_u32(table, "member", &pointer)?;
        if !member_ids.contains(&member) {
            return Err(Failure::validation(
                Some(pointer),
                "A reference does not exist.",
            ));
        }
        let force = optional_vec3(table, "force_per_length", &pointer)?;
        let moment = optional_vec3(table, "moment_per_length", &pointer)?;
        loads.push(json!({
            "member": member,
            "force_per_length": force,
            "moment_per_length": moment,
        }));
    }
    Ok(loads)
}

const TEMPERATURE_KEYS: [&str; 5] = [
    "member",
    "alpha_per_kelvin",
    "delta_t_kelvin",
    "gradient_y_kelvin_per_m",
    "gradient_z_kelvin_per_m",
];

fn parse_temperature_loads(
    items: Option<&Vec<Toml>>,
    parent: &str,
    member_ids: &BTreeSet<u64>,
) -> Result<Vec<Json>, Failure> {
    let Some(items) = items else {
        return Ok(Vec::new());
    };
    let mut loads = Vec::with_capacity(items.len());
    let mut seen = BTreeSet::new();
    for (index, item) in items.iter().enumerate() {
        let pointer = format!("{parent}/temperature_loads/{index}");
        let table = as_table(item, &pointer)?;
        reject_toml_keys(table, &TEMPERATURE_KEYS, &pointer)?;
        let member = required_u32(table, "member", &pointer)?;
        if !member_ids.contains(&member) {
            return Err(Failure::validation(
                Some(pointer),
                "A reference does not exist.",
            ));
        }
        if !seen.insert(member) {
            return Err(Failure::validation(
                Some(pointer),
                "An identifier is duplicated.",
            ));
        }
        let alpha = json_scalar(required_scalar(table, "alpha_per_kelvin", &pointer)?)?;
        let delta = json_scalar(required_scalar(table, "delta_t_kelvin", &pointer)?)?;
        let mut load = json!({
            "member": member,
            "alpha_per_kelvin": alpha,
            "delta_t_kelvin": delta,
        });
        for key in &TEMPERATURE_KEYS[3..] {
            if table.contains_key(*key) {
                load[*key] = json_scalar(required_scalar(table, key, &pointer)?)?;
            }
        }
        loads.push(load);
    }
    Ok(loads)
}

pub(super) struct CombinationRec {
    pub(super) id: String,
    pub(super) body: Json,
}

pub(super) fn parse_combinations(
    table: Option<&toml::Table>,
    cases: &BTreeSet<String>,
) -> Result<Vec<CombinationRec>, Failure> {
    let Some(table) = table else {
        return Ok(Vec::new());
    };
    if table.len() > MAX_COMBINATIONS {
        return Err(Failure::validation(
            Some("/combinations".to_string()),
            "A schema limit was exceeded.",
        ));
    }
    let mut combinations = Vec::with_capacity(table.len());
    for (index, (id, value)) in table.iter().enumerate() {
        let pointer = format!("/combinations/{index}");
        check_text_len(id, &pointer)?;
        let terms_table = as_table(value, &pointer)?;
        let mut terms = Vec::with_capacity(terms_table.len());
        for (case, factor) in terms_table {
            check_text_len(case, &pointer)?;
            if !cases.contains(case) {
                return Err(Failure::validation(
                    Some(pointer),
                    "A reference does not exist.",
                ));
            }
            let factor = json_scalar(expect_scalar(factor, &pointer)?)?;
            terms.push(json!({"case": case, "factor": factor}));
        }
        terms.sort_by(|left, right| {
            left["case"]
                .as_str()
                .unwrap_or("")
                .as_bytes()
                .cmp(right["case"].as_str().unwrap_or("").as_bytes())
        });
        combinations.push(CombinationRec {
            id: id.clone(),
            body: json!({"id": id, "terms": terms}),
        });
    }
    combinations.sort_by_cached_key(|combination| order::natural_key(combination.id.as_bytes()));
    Ok(combinations)
}

pub(super) fn case_name_set(items: &[Json]) -> Result<BTreeSet<String>, Failure> {
    if items.len() > MAX_CASES {
        return Err(Failure::validation(
            Some("/cases".to_string()),
            "A schema limit was exceeded.",
        ));
    }
    let mut names = BTreeSet::new();
    for (index, item) in items.iter().enumerate() {
        let pointer = format!("/cases/{index}");
        let case = as_object(item, &pointer)?;
        let name = json_text_field(case, "name", &pointer)?;
        if !names.insert(name) {
            return Err(Failure::validation(
                Some(pointer),
                "An identifier is duplicated.",
            ));
        }
    }
    Ok(names)
}

pub(super) fn write_cases(
    out: &mut Out,
    items: &[Json],
    nodes: &[Json],
    members: &[Json],
    shells: &[Json],
) -> Result<BTreeSet<String>, Failure> {
    if items.len() > MAX_CASES {
        return Err(Failure::validation(
            Some("/cases".to_string()),
            "A schema limit was exceeded.",
        ));
    }
    let node_ids = node_dims(nodes)?;
    let panel_nodes: BTreeSet<u64> = node_ids.keys().copied().collect();
    let member_ids = ids_at(members, "/model/members")?;
    let shell_ids = ids_at(shells, "/model/shells")?;
    let all: BTreeSet<String> = items
        .iter()
        .filter_map(|item| Some(item.get("name")?.as_str()?.to_string()))
        .collect();
    let mut names = BTreeSet::new();
    let mut load_count = 0usize;
    for (index, item) in items.iter().enumerate() {
        let pointer = format!("/cases/{index}");
        let case = as_object(item, &pointer)?;
        reject_json_keys(case, &CASE_KEYS, &pointer)?;
        let name = json_text_field(case, "name", &pointer)?;
        if !names.insert(name.clone()) {
            return Err(Failure::validation(
                Some(pointer),
                "An identifier is duplicated.",
            ));
        }
        let loads = required_array(case, "loads", &format!("{pointer}/loads"))?;
        let member_loads = json_items(case, "member_loads", &format!("{pointer}/member_loads"))?;
        let mut span_loads = Vec::with_capacity(SPAN_LOADS.len());
        for kind in &SPAN_LOADS {
            let items = json_items(case, kind.key, &format!("{pointer}/{}", kind.key))?;
            load_count = load_count.saturating_add(items.len());
            span_loads.push((kind, items));
        }
        let temperature_loads = json_items(
            case,
            "temperature_loads",
            &format!("{pointer}/temperature_loads"),
        )?;
        let surface_loads = json_items(case, "surface_loads", &format!("{pointer}/surface_loads"))?;
        let pressure_loads =
            json_items(case, "pressure_loads", &format!("{pointer}/pressure_loads"))?;
        let area_loads = json_items(case, "area_loads", &format!("{pointer}/area_loads"))?;
        let mut case_lists = Vec::with_capacity(lists::CASE_LISTS.len());
        for list in &lists::CASE_LISTS {
            let items = json_items(case, list.key, &format!("{pointer}/{}", list.key))?;
            load_count = load_count.saturating_add(items.len());
            case_lists.push(items);
        }
        load_count = load_count
            .saturating_add(loads.len())
            .saturating_add(member_loads.len())
            .saturating_add(temperature_loads.len())
            .saturating_add(surface_loads.len())
            .saturating_add(pressure_loads.len())
            .saturating_add(area_loads.len());
        if load_count > MAX_LOADS {
            return Err(Failure::validation(
                Some(pointer),
                "A schema limit was exceeded.",
            ));
        }
        out.header("[[cases]]");
        out.entry("name", &quoted(&name));
        if let Some(gravity) = case.get("self_weight") {
            let gravity = json_vec3(gravity, &format!("{pointer}/self_weight"))?;
            out.entry("self_weight", &format_vec3_text(gravity)?);
        }
        seismic::write(out, case, &pointer, &all)?;
        for (load_index, load) in loads.iter().enumerate() {
            let load_pointer = format!("{pointer}/loads/{load_index}");
            let load = as_object(load, &load_pointer)?;
            reject_json_keys(load, &["node", "values"], &load_pointer)?;
            let node = json_u32_field(load, "node", &load_pointer)?;
            if !node_ids.contains_key(&node) {
                return Err(Failure::validation(
                    Some(load_pointer),
                    "A reference does not exist.",
                ));
            }
            let values = json_components(
                load.get("values").ok_or_else(|| {
                    Failure::validation(Some(load_pointer.clone()), "A required field is missing.")
                })?,
                &load_pointer,
            )?;
            out.header("[[cases.loads]]");
            out.entry("node", &node.to_string());
            for (dof, value) in values {
                out.entry(force_key(&dof)?, &format_f64(value)?);
            }
        }
        for (load_index, load) in member_loads.iter().enumerate() {
            let load_pointer = format!("{pointer}/member_loads/{load_index}");
            let load = as_object(load, &load_pointer)?;
            reject_json_keys(
                load,
                &["member", "force_per_length", "moment_per_length"],
                &load_pointer,
            )?;
            let member = json_u32_field(load, "member", &load_pointer)?;
            if !member_ids.contains(&member) {
                return Err(Failure::validation(
                    Some(load_pointer),
                    "A reference does not exist.",
                ));
            }
            let force = json_vec3(
                load.get("force_per_length").ok_or_else(|| {
                    Failure::validation(Some(load_pointer.clone()), "A required field is missing.")
                })?,
                &load_pointer,
            )?;
            let moment = json_vec3(
                load.get("moment_per_length").ok_or_else(|| {
                    Failure::validation(Some(load_pointer.clone()), "A required field is missing.")
                })?,
                &load_pointer,
            )?;
            out.header("[[cases.member_loads]]");
            out.entry("member", &member.to_string());
            if !is_zero_vec(force) {
                out.entry("force_per_length", &format_vec3_text(force)?);
            }
            if !is_zero_vec(moment) {
                out.entry("moment_per_length", &format_vec3_text(moment)?);
            }
        }
        for (kind, items) in &span_loads {
            write_span_loads(out, kind, items, &pointer, &member_ids)?;
        }
        let mut seen_temperature = BTreeSet::new();
        for (load_index, load) in temperature_loads.iter().enumerate() {
            let load_pointer = format!("{pointer}/temperature_loads/{load_index}");
            let load = as_object(load, &load_pointer)?;
            reject_json_keys(load, &TEMPERATURE_KEYS, &load_pointer)?;
            let member = json_u32_field(load, "member", &load_pointer)?;
            if !member_ids.contains(&member) {
                return Err(Failure::validation(
                    Some(load_pointer),
                    "A reference does not exist.",
                ));
            }
            if !seen_temperature.insert(member) {
                return Err(Failure::validation(
                    Some(load_pointer),
                    "An identifier is duplicated.",
                ));
            }
            let alpha = json_f64(load.get("alpha_per_kelvin").ok_or_else(|| {
                Failure::validation(Some(load_pointer.clone()), "A required field is missing.")
            })?)?;
            let delta = json_f64(load.get("delta_t_kelvin").ok_or_else(|| {
                Failure::validation(Some(load_pointer.clone()), "A required field is missing.")
            })?)?;
            out.header("[[cases.temperature_loads]]");
            out.entry("member", &member.to_string());
            out.entry("alpha_per_kelvin", &format_f64(alpha)?);
            out.entry("delta_t_kelvin", &format_f64(delta)?);
            for key in &TEMPERATURE_KEYS[3..] {
                if let Some(value) = load.get(*key) {
                    out.entry(key, &format_f64(json_f64(value)?)?);
                }
            }
        }
        shells::write_loads(out, surface_loads, &pointer, &shell_ids)?;
        areas::write(out, &areas::PRESSURE, pressure_loads, &pointer, &shell_ids)?;
        areas::write(out, &areas::AREA, area_loads, &pointer, &panel_nodes)?;
        for (list, items) in lists::CASE_LISTS.iter().zip(case_lists) {
            list.write(out, items, &pointer)?;
        }
    }
    Ok(names)
}

pub(super) fn write_combinations(
    out: &mut Out,
    items: &[Json],
    cases: &BTreeSet<String>,
) -> Result<(), Failure> {
    if items.len() > MAX_COMBINATIONS {
        return Err(Failure::validation(
            Some("/combinations".to_string()),
            "A schema limit was exceeded.",
        ));
    }
    let mut records = Vec::with_capacity(items.len());
    let mut seen_ids = BTreeSet::new();
    for (index, item) in items.iter().enumerate() {
        let pointer = format!("/combinations/{index}");
        let combination = as_object(item, &pointer)?;
        reject_json_keys(combination, &["id", "terms"], &pointer)?;
        let id = json_text_field(combination, "id", &pointer)?;
        if !seen_ids.insert(id.clone()) {
            return Err(Failure::validation(
                Some(pointer),
                "An identifier is duplicated.",
            ));
        }
        let term_items = required_array(combination, "terms", &format!("{pointer}/terms"))?;
        let mut terms = Vec::with_capacity(term_items.len());
        let mut seen_cases = BTreeSet::new();
        for (term_index, term) in term_items.iter().enumerate() {
            let term_pointer = format!("{pointer}/terms/{term_index}");
            let term = as_object(term, &term_pointer)?;
            reject_json_keys(term, &["case", "factor"], &term_pointer)?;
            let case = json_text_field(term, "case", &term_pointer)?;
            if !cases.contains(&case) {
                return Err(Failure::validation(
                    Some(term_pointer),
                    "A reference does not exist.",
                ));
            }
            if !seen_cases.insert(case.clone()) {
                return Err(Failure::validation(
                    Some(term_pointer),
                    "A term is repeated.",
                ));
            }
            let factor = json_f64(term.get("factor").ok_or_else(|| {
                Failure::validation(Some(term_pointer.clone()), "A required field is missing.")
            })?)?;
            terms.push((case, factor));
        }
        terms.sort_by(|left, right| left.0.as_bytes().cmp(right.0.as_bytes()));
        records.push((id, terms));
    }
    records.sort_by_cached_key(|(id, _)| order::natural_key(id.as_bytes()));
    for (id, terms) in records {
        out.header_named("combinations", &id);
        for (case, factor) in terms {
            out.entry(&case, &format_f64(factor)?);
        }
    }
    Ok(())
}

fn force_key(dof: &str) -> Result<&'static str, Failure> {
    LOAD_PAIRS
        .iter()
        .find(|(_, mapped)| *mapped == dof)
        .map(|(key, _)| *key)
        .ok_or_else(|| Failure::validation(None, "A degree of freedom is not recognized."))
}
