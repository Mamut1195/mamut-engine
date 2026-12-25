// SPDX-License-Identifier: AGPL-3.0-only

//! Fields of the TOML blocks that match JSON. Written by scripts/generate-fields.py:
//! change the schema.

use super::fields::{
    may, need, Field,
    Kind::{Flag, Integer, Integers, Number, Numbers, PairLists, Pairs, Rows, Table, Tables, Text, Texts},
};

const CONCRETE_HOOPS_CORE: &[Field] = &[
    need("kind", Text),
    may("diameter", Number),
    may("area", Number),
    may("width", Number),
    may("height", Number),
    may("area_along_width", Number),
    may("area_along_height", Number),
    may("gaps", Numbers),
];

const CONCRETE_HOOPS: &[Field] = &[
    need("core", Table(CONCRETE_HOOPS_CORE)),
    need("spacing", Number),
    need("clear_spacing", Number),
    need("strength", Number),
    need("longitudinal_area", Number),
];

const DESIGN_CONCRETE_CURVE: &[Field] = &[
    need("kind", Text),
    may("stress", Number),
    may("depth_ratio", Number),
    may("strength", Number),
    may("peak_strain", Number),
    may("exponent", Number),
    may("points", Pairs),
    may("modulus", Number),
    may("last_strain", Number),
    may("hoops", Table(CONCRETE_HOOPS)),
];

const DESIGN_CONCRETE: &[Field] = &[
    need("id", Text),
    may("curve", Table(DESIGN_CONCRETE_CURVE)),
    may("hinge_curve", Table(DESIGN_CONCRETE_CURVE)),
    may("service_modulus", Number),
];

const DESIGN_STEEL_CURVE: &[Field] = &[
    need("kind", Text),
    may("modulus", Number),
    may("yield_stress", Number),
    may("points", Pairs),
];

const DESIGN_STEEL: &[Field] = &[
    need("id", Text),
    may("curve", Table(DESIGN_STEEL_CURVE)),
    may("hinge_curve", Table(DESIGN_STEEL_CURVE)),
    may("service_modulus", Number),
];

const SECTION_OUTLINE: &[Field] = &[
    need("kind", Text),
    may("width", Number),
    may("height", Number),
    may("holes", PairLists),
    may("diameter", Number),
    may("points", Pairs),
];

const SECTION_REGION: &[Field] = &[
    need("concrete", Text),
    need("shape", Table(SECTION_OUTLINE)),
];

const SECTION_BARS_LAYOUT: &[Field] = &[
    need("kind", Text),
    may("points", Pairs),
    may("width", Number),
    may("height", Number),
    may("cover", Number),
    may("along_width", Integer),
    may("along_height", Integer),
    may("radius", Number),
    may("count", Integer),
];

const BAR_OPTION: &[Field] = &[
    need("area", Number),
    need("layout", Table(SECTION_BARS_LAYOUT)),
];

const SECTION_BARS: &[Field] = &[
    need("steel", Text),
    may("area", Number),
    may("layout", Table(SECTION_BARS_LAYOUT)),
    may("options", Tables(BAR_OPTION)),
];

const SECTION_DEMAND: &[Field] = &[
    need("id", Text),
    need("force", Numbers),
];

const SECTION_DIAGRAM: &[Field] = &[
    need("angle", Number),
    need("points", Integer),
];

const STRENGTH_OPTIONS: &[Field] = &[
    need("crushing", Number),
    may("uniform", Number),
    may("steel_limit", Number),
    may("factors", Pairs),
    may("compression_cap", Number),
    may("demands", Tables(SECTION_DEMAND)),
    may("diagrams", Tables(SECTION_DIAGRAM)),
];

const HINGE_OPTIONS: &[Field] = &[
    need("crushing", Number),
    may("uniform", Number),
    may("steel_limit", Number),
    may("factor", Number),
];

const SECTION_CRACKS: &[Field] = &[
    need("spacing", Number),
    need("stiffening", Number),
];

const BOND_OPTIONS: &[Field] = &[
    need("depth", Number),
    need("cover_factor", Number),
    need("bond_factor", Number),
    need("tensile_strength", Number),
    need("modular_ratio", Number),
    need("mean_tension", Number),
    may("least_strain", Number),
];

const CURVATURE_OPTIONS: &[Field] = &[
    need("tensile_strength", Number),
    need("persistence", Number),
    may("shrinkage", Number),
];

const SERVICE_OPTIONS: &[Field] = &[
    may("cracks", Table(SECTION_CRACKS)),
    may("bond", Table(BOND_OPTIONS)),
    may("widest_crack", Number),
    may("curvature", Table(CURVATURE_OPTIONS)),
    may("demands", Tables(SECTION_DEMAND)),
];

const WEB_STIRRUPS: &[Field] = &[
    need("area", Number),
    need("legs", Integer),
    need("spacing", Number),
    need("strength", Number),
];

const WEB_TORSION_OPTIONS: &[Field] = &[
    need("thickness", Number),
    need("longitudinal_area", Number),
    need("longitudinal_strength", Number),
];

const WEB_DEMAND: &[Field] = &[
    need("id", Text),
    need("shear", Number),
    may("torsion", Number),
];

const DESIGN_WEB: &[Field] = &[
    need("id", Text),
    need("width", Number),
    need("lever_arm", Number),
    need("concrete", Number),
    need("strut_stress", Number),
    may("strut_cot", Number),
    may("strut_cot_range", Numbers),
    may("stirrups", Table(WEB_STIRRUPS)),
    may("stirrup_options", Tables(WEB_STIRRUPS)),
    may("torsion", Table(WEB_TORSION_OPTIONS)),
    may("demands", Tables(WEB_DEMAND)),
];

const PLAIN_STRENGTH: &[Field] = &[
    may("y", Number),
    may("z", Number),
    may("torsion", Number),
];

const SHEAR_DEMAND: &[Field] = &[
    need("id", Text),
    need("shear", Numbers),
    may("torsion", Number),
];

const SHEAR_OPTIONS: &[Field] = &[
    may("y", Text),
    may("z", Text),
    may("exponent", Number),
    may("plain", Table(PLAIN_STRENGTH)),
    may("demands", Tables(SHEAR_DEMAND)),
];

const DESIGN_SECTION: &[Field] = &[
    need("id", Text),
    need("concrete", Text),
    may("centered", Flag),
    need("shape", Table(SECTION_OUTLINE)),
    may("regions", Tables(SECTION_REGION)),
    may("bars", Tables(SECTION_BARS)),
    may("strength", Table(STRENGTH_OPTIONS)),
    may("hinge", Table(HINGE_OPTIONS)),
    may("service", Table(SERVICE_OPTIONS)),
    may("webs", Tables(DESIGN_WEB)),
    may("shear", Table(SHEAR_OPTIONS)),
];

const TRUSS_SLENDERNESS: &[Field] = &[
    need("stiffness", Number),
    may("length_factor", Number),
    may("bow", Number),
];

const TRUSS_GRID: &[Field] = &[
    may("planes", Numbers),
    may("columns", Integer),
    may("size", Numbers),
    may("steel_ratio", Number),
    need("edge", Text),
    need("floor", Text),
    may("web", Text),
];

const TRUSS_CONCRETE: &[Field] = &[
    need("thickness", Number),
    need("faces", Numbers),
    need("strut_stress", Number),
    need("node_stress", Number),
];

const TRUSS_TIE: &[Field] = &[
    need("id", Text),
    need("stress", Number),
    need("areas", Numbers),
];

const TRUSS_NODE: &[Field] = &[
    need("id", Text),
    need("at", Numbers),
    may("size", Numbers),
    may("stress", Number),
];

const TRUSS_BAR: &[Field] = &[
    need("id", Text),
    need("nodes", Texts),
    may("compression", Number),
    may("tension", Number),
    may("strut", Flag),
    may("tie", Text),
];

const TRUSS_LOAD: &[Field] = &[
    need("nodes", Texts),
    may("shear", Texts),
];

const TRUSS_FORCE: &[Field] = &[
    need("node", Text),
    need("force", Numbers),
];

const TRUSS_DEMAND: &[Field] = &[
    need("id", Text),
    need("forces", Tables(TRUSS_FORCE)),
];

const TRUSS_DESIGN: &[Field] = &[
    need("id", Text),
    may("strips", Texts),
    may("across", Text),
    may("supports", Texts),
    may("section", Text),
    may("slenderness", Table(TRUSS_SLENDERNESS)),
    may("strength", Texts),
    may("grid", Table(TRUSS_GRID)),
    may("concrete", Table(TRUSS_CONCRETE)),
    may("ties", Tables(TRUSS_TIE)),
    may("nodes", Tables(TRUSS_NODE)),
    may("bars", Tables(TRUSS_BAR)),
    may("loads", Tables(TRUSS_LOAD)),
    may("demands", Tables(TRUSS_DEMAND)),
];

pub(super) const CONCRETE_SECTIONS_OPTIONS: &[Field] = &[
    may("concretes", Tables(DESIGN_CONCRETE)),
    may("steels", Tables(DESIGN_STEEL)),
    may("sections", Tables(DESIGN_SECTION)),
    may("trusses", Tables(TRUSS_DESIGN)),
];

const SLENDERNESS_OPTIONS: &[Field] = &[
    need("stiffness", Numbers),
    may("length_factors", Numbers),
    may("bow", Numbers),
];

const MEMBER_DESIGN: &[Field] = &[
    may("members", Integers),
    may("strips", Texts),
    need("section", Text),
    may("range", Numbers),
    may("strength", Texts),
    may("service", Texts),
    may("shear_tension", Flag),
    may("slenderness", Table(SLENDERNESS_OPTIONS)),
];

const WALL_DESIGN: &[Field] = &[
    need("group", Text),
    may("stories", Texts),
    need("section", Text),
    need("along", Numbers),
    may("origin", Numbers),
    may("strength", Texts),
    may("service", Texts),
    may("shear_tension", Flag),
    may("shear_factor", Number),
    may("slenderness", Table(SLENDERNESS_OPTIONS)),
    may("sway", Rows),
];

const SLAB_PUNCHING_PERIMETERS_REINFORCEMENT: &[Field] = &[
    need("area", Number),
    need("spacing", Number),
    need("strength", Number),
    need("strut_cot", Number),
];

const SLAB_PUNCHING_PERIMETERS: &[Field] = &[
    need("distance", Number),
    need("depth", Number),
    need("strength", Number),
    may("reinforcement", Table(SLAB_PUNCHING_PERIMETERS_REINFORCEMENT)),
];

const SLAB_PUNCHING: &[Field] = &[
    need("corners", Text),
    need("moment_shares", Numbers),
    may("overhang", Number),
    may("opening_distance", Number),
    need("perimeters", Tables(SLAB_PUNCHING_PERIMETERS)),
];

const SLAB_COLUMN: &[Field] = &[
    need("id", Text),
    need("node", Integer),
    may("size", Numbers),
    may("diameter", Number),
    may("bands", Numbers),
    may("punching", Table(SLAB_PUNCHING)),
];

const SLAB_DESIGN: &[Field] = &[
    need("id", Text),
    need("shells", Integers),
    need("along", Numbers),
    may("across", Numbers),
    may("up", Numbers),
    need("strength", Texts),
    may("sections", Texts),
    may("shear_tension", Flag),
    may("centers", Flag),
    may("service", Texts),
    may("columns", Tables(SLAB_COLUMN)),
];

const FOOTING_DESIGN_MORE_COLUMNS: &[Field] = &[
    need("node", Integer),
    may("size", Numbers),
    may("diameter", Number),
    may("punching", Table(SLAB_PUNCHING)),
];

const FOOTING_DESIGN: &[Field] = &[
    need("footing", Text),
    may("size", Numbers),
    may("diameter", Number),
    need("strength", Texts),
    may("service", Texts),
    may("sections", Texts),
    may("shear_distances", Numbers),
    may("shear_tension", Flag),
    may("bands", Numbers),
    may("punching", Table(SLAB_PUNCHING)),
    may("more_columns", Tables(FOOTING_DESIGN_MORE_COLUMNS)),
];

const STRAP_DESIGN_COLUMNS: &[Field] = &[
    may("size", Numbers),
    may("diameter", Number),
];

const STRAP_DESIGN: &[Field] = &[
    need("strap", Text),
    need("columns", Tables(STRAP_DESIGN_COLUMNS)),
    need("section", Text),
    may("strength", Texts),
    may("service", Texts),
    may("shear_distance", Number),
    may("shear_tension", Flag),
];

const BEAM_DEFLECTION: &[Field] = &[
    need("id", Text),
    need("members", Integers),
    need("service", Texts),
    may("reference", Text),
];

const CAPACITY_SHEAR: &[Field] = &[
    need("id", Text),
    need("members", Integers),
    need("axis", Text),
    need("strength", Texts),
];

const JOINT_DIRECTION: &[Field] = &[
    need("toward", Numbers),
    may("shear_strength", Number),
];

const CONCRETE_JOINT: &[Field] = &[
    need("node", Integer),
    need("strength", Texts),
    need("directions", Tables(JOINT_DIRECTION)),
];

pub(super) const CONCRETE_DESIGN: &[Field] = &[
    may("concretes", Tables(DESIGN_CONCRETE)),
    may("steels", Tables(DESIGN_STEEL)),
    may("sections", Tables(DESIGN_SECTION)),
    may("members", Tables(MEMBER_DESIGN)),
    may("walls", Tables(WALL_DESIGN)),
    may("trusses", Tables(TRUSS_DESIGN)),
    may("slabs", Tables(SLAB_DESIGN)),
    may("footings", Tables(FOOTING_DESIGN)),
    may("straps", Tables(STRAP_DESIGN)),
    may("deflections", Tables(BEAM_DEFLECTION)),
    may("capacity_shears", Tables(CAPACITY_SHEAR)),
    may("joints", Tables(CONCRETE_JOINT)),
];

const FOUNDATION_FOOTING: &[Field] = &[
    need("id", Text),
    need("node", Integer),
    may("more_nodes", Integers),
    need("size", Numbers),
    need("thickness", Number),
    may("along", Numbers),
    may("offset", Numbers),
    may("weight", Number),
    may("water_pressure", Number),
    may("passive", Number),
    may("depth", Number),
    may("overburden", Number),
    may("soil", Text),
    may("strength", Texts),
];

const FOUNDATIONS_STRAPS: &[Field] = &[
    need("id", Text),
    need("footings", Texts),
];

const FOUNDATION_SOIL_SLIDING: &[Field] = &[
    need("friction", Number),
    may("adhesion", Number),
];

const FOUNDATION_SOIL_BEARING_RIGIDITY: &[Field] = &[
    need("shear_modulus", Number),
    may("volumetric_strain", Number),
];

const FOUNDATION_SOIL_BEARING_SEISMIC: &[Field] = &[
    need("from", Texts),
    need("horizontal", Number),
    may("vertical", Number),
];

const FOUNDATION_SOIL_BEARING: &[Field] = &[
    need("methods", Texts),
    need("cohesion", Number),
    need("friction_angle", Number),
    need("unit_weight", Number),
    may("base_adhesion", Number),
    may("local_shear", Flag),
    may("rigidity", Table(FOUNDATION_SOIL_BEARING_RIGIDITY)),
    may("seismic", Table(FOUNDATION_SOIL_BEARING_SEISMIC)),
];

const FOUNDATION_SOIL: &[Field] = &[
    need("id", Text),
    may("pressure", Number),
    may("sliding", Table(FOUNDATION_SOIL_SLIDING)),
    may("bearing", Table(FOUNDATION_SOIL_BEARING)),
];

const FOUNDATIONS_WEIGHT_FACTORS: &[Field] = &[
    need("from", Text),
    need("factor", Number),
];

const FOUNDATIONS_RESISTANCE_FACTORS: &[Field] = &[
    may("overturning", Number),
    may("sliding", Number),
    may("uplift", Number),
    may("bearing", Number),
];

const FOUNDATION_LAYER_CONSOLIDATION_INDICES: &[Field] = &[
    need("compression", Number),
    need("recompression", Number),
    need("void_ratio", Number),
    may("preconsolidation", Number),
    may("overconsolidation_ratio", Number),
];

const FOUNDATION_LAYER_CONSOLIDATION: &[Field] = &[
    may("volume_compressibility", Number),
    may("indices", Table(FOUNDATION_LAYER_CONSOLIDATION_INDICES)),
];

const FOUNDATION_LAYER: &[Field] = &[
    need("thickness", Number),
    need("modulus", Number),
    need("poisson", Number),
    need("unit_weight", Number),
    may("consolidation", Table(FOUNDATION_LAYER_CONSOLIDATION)),
];

const FOUNDATIONS_SETTLEMENT: &[Field] = &[
    need("service", Texts),
    need("layers", Tables(FOUNDATION_LAYER)),
];

pub(super) const FOUNDATIONS: &[Field] = &[
    need("footings", Tables(FOUNDATION_FOOTING)),
    may("straps", Tables(FOUNDATIONS_STRAPS)),
    may("soils", Tables(FOUNDATION_SOIL)),
    may("weight_factors", Tables(FOUNDATIONS_WEIGHT_FACTORS)),
    may("resistance_factors", Table(FOUNDATIONS_RESISTANCE_FACTORS)),
    may("settlement", Table(FOUNDATIONS_SETTLEMENT)),
];

const RETAINING_WALL_STEM: &[Field] = &[
    need("height", Number),
    need("top", Number),
    may("front_batter", Number),
    may("back_batter", Number),
];

const RETAINING_WALL_KEY: &[Field] = &[
    need("from_toe", Number),
    need("width", Number),
    need("depth", Number),
];

const RETAINING_LAYER: &[Field] = &[
    need("thickness", Number),
    need("unit_weight", Number),
    may("saturated_unit_weight", Number),
    may("friction_angle", Number),
    may("cohesion", Number),
    may("overconsolidation_ratio", Number),
];

const RETAINING_BACKFILL: &[Field] = &[
    need("height", Number),
    may("slope", Number),
    need("layers", Tables(RETAINING_LAYER)),
    may("water_depth", Number),
    may("surcharge", Number),
    may("crack_water", Flag),
];

const RETAINING_PRESSURE: &[Field] = &[
    need("method", Text),
    may("wall_friction", Number),
    may("coefficients", Numbers),
    may("inclination", Number),
    may("seismic_increments", Numbers),
];

const RETAINING_FRONT_PASSIVE: &[Field] = &[
    need("pressure", Table(RETAINING_PRESSURE)),
    may("ignored_depth", Number),
    may("factor", Number),
];

const RETAINING_FRONT: &[Field] = &[
    need("height", Number),
    need("layers", Tables(RETAINING_LAYER)),
    may("water_depth", Number),
    may("passive", Table(RETAINING_FRONT_PASSIVE)),
];

const RETAINING_SEISMIC: &[Field] = &[
    need("horizontal", Number),
    may("vertical", Number),
    need("height_ratio", Number),
    may("inertia", Number),
    may("surcharge", Number),
];

const RETAINING_STEM_CUT: &[Field] = &[
    may("height", Number),
    may("section", Text),
    may("shear_distance", Number),
];

const RETAINING_CUT: &[Field] = &[
    may("section", Text),
    may("shear_distance", Number),
];

const RETAINING_WALL_CONCRETE: &[Field] = &[
    need("strength", Texts),
    may("service", Texts),
    may("shear_tension", Flag),
    may("stem", Tables(RETAINING_STEM_CUT)),
    may("toe", Table(RETAINING_CUT)),
    may("heel", Table(RETAINING_CUT)),
    may("key", Table(RETAINING_CUT)),
];

const RETAINING_WALL: &[Field] = &[
    need("id", Text),
    need("toe", Number),
    need("heel", Number),
    need("base_thickness", Number),
    need("stem", Table(RETAINING_WALL_STEM)),
    may("key", Table(RETAINING_WALL_KEY)),
    need("unit_weight", Number),
    need("backfill", Table(RETAINING_BACKFILL)),
    may("front", Table(RETAINING_FRONT)),
    may("water_unit_weight", Number),
    may("uplift", Numbers),
    need("plane_pressure", Table(RETAINING_PRESSURE)),
    may("stem_pressure", Table(RETAINING_PRESSURE)),
    may("seismic", Table(RETAINING_SEISMIC)),
    may("soil", Text),
    may("depth", Number),
    may("overburden", Number),
    may("strength", Texts),
    may("concrete", Table(RETAINING_WALL_CONCRETE)),
];

const RETAINING_CASE_FACTORS: &[Field] = &[
    may("concrete", Number),
    may("heel_soil", Number),
    may("toe_soil", Number),
    may("surcharge_weight", Number),
    may("earth", Number),
    may("surcharge", Number),
    may("water", Number),
    may("seismic", Number),
    may("inertia", Number),
    may("uplift", Number),
    may("passive", Number),
];

const RETAINING_CASE: &[Field] = &[
    need("id", Text),
    need("factors", Table(RETAINING_CASE_FACTORS)),
];

const RETAINING_WALLS_CONCRETE_DESIGN: &[Field] = &[
    may("concretes", Tables(DESIGN_CONCRETE)),
    may("steels", Tables(DESIGN_STEEL)),
    may("sections", Tables(DESIGN_SECTION)),
];

pub(super) const RETAINING_WALLS: &[Field] = &[
    need("walls", Tables(RETAINING_WALL)),
    need("cases", Tables(RETAINING_CASE)),
    may("soils", Tables(FOUNDATION_SOIL)),
    may("resistance_factors", Table(FOUNDATIONS_RESISTANCE_FACTORS)),
    may("concrete_design", Table(RETAINING_WALLS_CONCRETE_DESIGN)),
];

const CONNECTION_GRID: &[Field] = &[
    need("count", Integers),
    need("spacing", Numbers),
    may("center", Numbers),
    may("angle", Number),
];

const CONNECTION_STIFFNESS: &[Field] = &[
    need("shear", Number),
    need("axial", Number),
];

const CONNECTION_BOLTS_STRENGTH: &[Field] = &[
    may("shear", Number),
    may("tension", Number),
    may("interaction", Number),
];

const CONNECTION_CURVE_ANGLE: &[Field] = &[
    need("angle", Number),
    need("points", Pairs),
];

const CONNECTION_CURVE: &[Field] = &[
    may("ultimate", Number),
    may("rate", Number),
    may("exponent", Number),
    may("limit", Number),
    may("points", Pairs),
    may("angles", Tables(CONNECTION_CURVE_ANGLE)),
];

const CONNECTION_BOLTS: &[Field] = &[
    need("diameter", Number),
    may("grid", Table(CONNECTION_GRID)),
    may("points", Pairs),
    may("hole", Number),
    may("stiffness", Table(CONNECTION_STIFFNESS)),
    may("strength", Table(CONNECTION_BOLTS_STRENGTH)),
    may("curve", Table(CONNECTION_CURVE)),
];

const CONNECTION_WELDS: &[Field] = &[
    need("path", Pairs),
    need("throat", Number),
    may("stiffness", Table(CONNECTION_STIFFNESS)),
    may("strength", Number),
    may("curve", Table(CONNECTION_CURVE)),
    may("pieces", Integer),
];

const CONNECTION_GROUP_PLATE: &[Field] = &[
    need("thickness", Number),
    need("crushing", Number),
    need("tearing", Number),
    need("loaded", Flag),
    may("size", Numbers),
    may("outline", Pairs),
];

const CONNECTION_ACTION: &[Field] = &[
    need("id", Text),
    may("force", Numbers),
    may("moment", Numbers),
    may("at", Numbers),
];

const CONNECTION_GROUP: &[Field] = &[
    need("id", Text),
    need("method", Text),
    may("bolts", Tables(CONNECTION_BOLTS)),
    may("welds", Tables(CONNECTION_WELDS)),
    may("plates", Tables(CONNECTION_GROUP_PLATE)),
    may("actions", Tables(CONNECTION_ACTION)),
];

const CONNECTION_PLATE: &[Field] = &[
    need("thickness", Number),
    may("size", Numbers),
    may("outline", Pairs),
];

const CONNECTION_ANCHORS: &[Field] = &[
    need("stiffness", Number),
    may("grid", Table(CONNECTION_GRID)),
    may("points", Pairs),
    may("strength", Number),
];

const CONNECTION_BASE_PLATE_BENDING: &[Field] = &[
    need("column", Numbers),
    may("stress", Number),
    may("anchor_width", Number),
];

const CONNECTION_BASE_PLATE: &[Field] = &[
    need("id", Text),
    need("method", Text),
    need("plate", Table(CONNECTION_PLATE)),
    need("modulus", Number),
    need("actions", Tables(CONNECTION_ACTION)),
    may("strength", Number),
    may("anchors", Tables(CONNECTION_ANCHORS)),
    may("bending", Table(CONNECTION_BASE_PLATE_BENDING)),
];

const CONNECTION_PULL: &[Field] = &[
    need("id", Text),
    need("force", Number),
];

const CONNECTION_TEE_STIFFNESS: &[Field] = &[
    need("modulus", Number),
    need("bolt", Number),
];

const CONNECTION_TEE: &[Field] = &[
    need("id", Text),
    need("arm", Number),
    need("overhang", Number),
    need("lengths", Numbers),
    need("thickness", Number),
    need("stress", Number),
    need("bolt", Number),
    need("actions", Tables(CONNECTION_PULL)),
    may("stiffness", Table(CONNECTION_TEE_STIFFNESS)),
];

const CONNECTION_HELD_BOLT: &[Field] = &[
    need("id", Text),
    need("arm", Number),
    need("edge", Number),
    need("backed", Flag),
    need("thickness", Number),
    need("stress", Number),
    need("actions", Tables(CONNECTION_PULL)),
];

const CONNECTION_TURN: &[Field] = &[
    need("id", Text),
    need("moment", Number),
];

const CONNECTION_END_PLATE: &[Field] = &[
    need("id", Text),
    need("width", Number),
    need("gage", Number),
    need("flange", Numbers),
    need("inner", Numbers),
    need("thickness", Number),
    need("stress", Number),
    need("actions", Tables(CONNECTION_TURN)),
    may("outer", Number),
];

const CONNECTION_FACE_LOAD: &[Field] = &[
    need("id", Text),
    may("force", Number),
    may("moments", Numbers),
];

const CONNECTION_TUBE_FACE: &[Field] = &[
    need("id", Text),
    need("width", Number),
    need("patch", Numbers),
    need("thickness", Number),
    need("stress", Number),
    need("actions", Tables(CONNECTION_FACE_LOAD)),
    may("offset", Number),
];

const CONNECTION_CORNERS: &[Field] = &[
    need("corners", Integers),
];

const CONNECTION_YIELD_LINE: &[Field] = &[
    need("id", Text),
    need("nodes", Rows),
    need("pieces", Tables(CONNECTION_CORNERS)),
    need("thickness", Number),
    need("stress", Number),
    need("actions", Tables(CONNECTION_PULL)),
    may("fixed", Tables(CONNECTION_CORNERS)),
];

const CONNECTION_HOLES: &[Field] = &[
    need("hole", Number),
    may("grid", Table(CONNECTION_GRID)),
    may("points", Pairs),
];

const CONNECTION_BLOCK_SHEAR: &[Field] = &[
    need("id", Text),
    need("plate", Table(CONNECTION_PLATE)),
    need("holes", Tables(CONNECTION_HOLES)),
    need("direction", Numbers),
    need("tension", Number),
    need("shear_net", Number),
    need("shear_gross", Number),
    need("actions", Tables(CONNECTION_PULL)),
    may("attached", Integers),
];

const CONNECTION_WHITMORE_SECTION: &[Field] = &[
    need("id", Text),
    need("plate", Table(CONNECTION_PLATE)),
    need("points", Pairs),
    need("direction", Numbers),
    need("angle", Number),
    may("stress", Number),
    may("actions", Tables(CONNECTION_PULL)),
];

const CONNECTION_BRACE_FORCE: &[Field] = &[
    need("id", Text),
    need("force", Number),
    may("shift", Number),
];

const CONNECTION_GUSSET: &[Field] = &[
    need("id", Text),
    need("beam", Number),
    need("column", Number),
    need("along_beam", Number),
    need("along_column", Number),
    need("angle", Number),
    need("actions", Tables(CONNECTION_BRACE_FORCE)),
    may("beam_group", Text),
    may("column_group", Text),
];

const CONNECTION_SPLICE_SECTION: &[Field] = &[
    need("depth", Number),
    need("widths", Numbers),
    need("flanges", Numbers),
    need("web", Number),
];

const CONNECTION_MEMBER_END: &[Field] = &[
    need("id", Text),
    may("axial", Number),
    may("shear", Number),
    may("moment", Number),
];

const CONNECTION_SPLICE: &[Field] = &[
    need("id", Text),
    need("section", Table(CONNECTION_SPLICE_SECTION)),
    need("sharing", Text),
    need("actions", Tables(CONNECTION_MEMBER_END)),
    may("flange_strengths", Numbers),
    may("web_group", Text),
];

const CONNECTION_PLATE_SECTION: &[Field] = &[
    need("at", Numbers),
    need("height", Number),
    need("thickness", Number),
    may("normal_stress", Number),
    may("shear_stress", Number),
    may("interaction", Number),
];

const CONNECTION_SHEAR_PLATE: &[Field] = &[
    need("id", Text),
    need("hinge", Numbers),
    need("actions", Tables(SECTION_DEMAND)),
    may("groups", Texts),
    may("sections", Tables(CONNECTION_PLATE_SECTION)),
];

const CONNECTION_DOUBLE_ANGLE: &[Field] = &[
    need("id", Text),
    need("web_group", Text),
    need("support_group", Text),
    need("actions", Tables(SECTION_DEMAND)),
    may("height", Number),
];

const CONNECTION_BEAM_MOMENTS: &[Field] = &[
    need("id", Text),
    need("moments", Numbers),
    may("column_shear", Number),
];

const CONNECTION_PANEL_CORNER: &[Field] = &[
    need("stiffness", Number),
    need("moment", Number),
];

const CONNECTION_PANEL: &[Field] = &[
    need("id", Text),
    need("width", Number),
    need("height", Number),
    need("thickness", Number),
    need("shear_modulus", Number),
    need("yield_stress", Number),
    need("actions", Tables(CONNECTION_BEAM_MOMENTS)),
    may("corner", Table(CONNECTION_PANEL_CORNER)),
];

const CONNECTION_SPRING: &[Field] = &[
    may("stiffness", Number),
    may("strength", Number),
    may("points", Pairs),
    may("capacity", Number),
];

const CONNECTION_COMPONENT: &[Field] = &[
    may("stiffness", Number),
    may("strength", Number),
    may("points", Pairs),
    may("capacity", Number),
    may("parallel", Tables(CONNECTION_SPRING)),
];

const CONNECTION_JOINT_ROW: &[Field] = &[
    need("height", Number),
    need("side", Text),
    need("components", Tables(CONNECTION_COMPONENT)),
];

const CONNECTION_JOINT_LOAD: &[Field] = &[
    need("id", Text),
    may("moment", Number),
    may("axial", Number),
];

const CONNECTION_ROW_GROUP: &[Field] = &[
    need("rows", Integers),
    need("strength", Number),
];

const CONNECTION_JOINT: &[Field] = &[
    need("id", Text),
    need("rows", Tables(CONNECTION_JOINT_ROW)),
    need("actions", Tables(CONNECTION_JOINT_LOAD)),
    may("row_groups", Tables(CONNECTION_ROW_GROUP)),
    may("rotations", Numbers),
];

pub(super) const CONNECTIONS: &[Field] = &[
    may("groups", Tables(CONNECTION_GROUP)),
    may("base_plates", Tables(CONNECTION_BASE_PLATE)),
    may("tees", Tables(CONNECTION_TEE)),
    may("held_bolts", Tables(CONNECTION_HELD_BOLT)),
    may("end_plates", Tables(CONNECTION_END_PLATE)),
    may("tube_faces", Tables(CONNECTION_TUBE_FACE)),
    may("yield_lines", Tables(CONNECTION_YIELD_LINE)),
    may("block_shears", Tables(CONNECTION_BLOCK_SHEAR)),
    may("whitmore_sections", Tables(CONNECTION_WHITMORE_SECTION)),
    may("gussets", Tables(CONNECTION_GUSSET)),
    may("splices", Tables(CONNECTION_SPLICE)),
    may("shear_plates", Tables(CONNECTION_SHEAR_PLATE)),
    may("double_angles", Tables(CONNECTION_DOUBLE_ANGLE)),
    may("panels", Tables(CONNECTION_PANEL)),
    may("joints", Tables(CONNECTION_JOINT)),
];

const CABLE_NODE: &[Field] = &[
    need("id", Text),
    need("position", Numbers),
    may("fixed", Texts),
];

const CABLE_MEMBER: &[Field] = &[
    need("id", Text),
    need("kind", Text),
    need("nodes", Texts),
    may("ea", Number),
    may("unstressed_length", Number),
    may("force", Number),
    may("force_density", Number),
    may("weight", Number),
    may("expansion", Number),
    may("acts", Text),
    may("tension_resistance", Number),
    may("compression_resistance", Number),
];

const CABLE_MEMBER_LOAD: &[Field] = &[
    need("member", Text),
    need("load", Numbers),
];

const CABLE_LOAD: &[Field] = &[
    need("id", Text),
    may("nodes", Tables(TRUSS_FORCE)),
    may("members", Tables(CABLE_MEMBER_LOAD)),
];

const CABLE_FACTORED: &[Field] = &[
    need("load", Text),
    need("factor", Number),
];

const CABLE_CONDITION: &[Field] = &[
    need("member", Text),
    may("length", Number),
    may("force", Number),
    may("unstressed_length", Number),
];

const CABLE_FORM: &[Field] = &[
    need("method", Text),
    may("loads", Tables(CABLE_FACTORED)),
    may("conditions", Tables(CABLE_CONDITION)),
];

const CABLE_SETTLEMENT: &[Field] = &[
    need("node", Text),
    need("displacement", Numbers),
];

const CABLE_CONTROL: &[Field] = &[
    need("method", Text),
    may("factors", Numbers),
    may("find_critical", Flag),
    may("node", Text),
    may("axis", Text),
    may("targets", Numbers),
    may("start_factor", Number),
    may("path_nodes", Texts),
    may("every_state", Flag),
    may("step", Number),
    may("max_step", Number),
    may("steps", Integer),
    may("unloading", Flag),
    may("load_range", Numbers),
    may("branch_steps", Integer),
];

const CABLE_CASE: &[Field] = &[
    need("id", Text),
    may("weight_factor", Number),
    may("constant", Tables(CABLE_FACTORED)),
    may("variable", Tables(CABLE_FACTORED)),
    may("temperature_change", Number),
    may("settlements", Tables(CABLE_SETTLEMENT)),
    may("control", Table(CABLE_CONTROL)),
];

const CABLE_NET: &[Field] = &[
    need("id", Text),
    need("nodes", Tables(CABLE_NODE)),
    need("members", Tables(CABLE_MEMBER)),
    may("loads", Tables(CABLE_LOAD)),
    may("form", Table(CABLE_FORM)),
    may("cases", Tables(CABLE_CASE)),
];

pub(super) const CABLE_NETWORK: &[Field] = &[
    need("networks", Tables(CABLE_NET)),
];

const LINE_CONDUCTOR: &[Field] = &[
    need("id", Text),
    need("ea", Number),
    need("weight", Number),
    need("diameter", Number),
    need("expansion", Number),
    may("strength", Number),
];

const LINE_WEATHER: &[Field] = &[
    need("id", Text),
    need("temperature", Number),
    may("ice_thickness", Number),
    may("ice_weight", Number),
    may("wind_pressure", Number),
    may("permanent_strain", Number),
];

const LINE_STRING: &[Field] = &[
    need("length", Number),
    need("weight", Number),
    may("wind_area", Number),
];

const LINE_TOWER: &[Field] = &[
    need("id", Text),
    need("position", Numbers),
    may("string", Table(LINE_STRING)),
];

const LINE_LIMIT: &[Field] = &[
    need("weather", Text),
    may("tension", Number),
    may("support_tension", Number),
];

const LINE_STRINGING: &[Field] = &[
    need("weather", Text),
    may("tension", Number),
    may("limits", Tables(LINE_LIMIT)),
];

const LINE_SPAN_STATE: &[Field] = &[
    need("tower", Text),
    may("weather", Text),
    may("broken", Flag),
];

const LINE_STATE: &[Field] = &[
    need("id", Text),
    need("weather", Text),
    may("spans", Tables(LINE_SPAN_STATE)),
];

const POWER_LINE: &[Field] = &[
    need("id", Text),
    need("conductor", Text),
    need("towers", Tables(LINE_TOWER)),
    need("stringing", Table(LINE_STRINGING)),
    need("states", Tables(LINE_STATE)),
    may("curve_points", Integer),
];

pub(super) const POWER_LINES: &[Field] = &[
    need("conductors", Tables(LINE_CONDUCTOR)),
    need("weathers", Tables(LINE_WEATHER)),
    need("lines", Tables(POWER_LINE)),
];
