// SPDX-License-Identifier: AGPL-3.0-only

//! `[foundations]`, beside any analysis of a structure. The engine checks ranges and references.

use super::fields::{
    may, need, read_block, write_block, Field,
    Kind::{Integer, Number, Numbers, Table, Tables, Text, Texts},
};
use super::*;

const FOUNDATIONS: &[Field] = &[
    need(
        "footings",
        Tables(&[
            need("id", Text),
            need("node", Integer),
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
        ]),
    ),
    may(
        "soils",
        Tables(&[
            need("id", Text),
            may("pressure", Number),
            may(
                "sliding",
                Table(&[need("friction", Number), may("adhesion", Number)]),
            ),
            may(
                "bearing",
                Table(&[
                    need("methods", Texts),
                    need("cohesion", Number),
                    need("friction_angle", Number),
                    need("unit_weight", Number),
                    may("base_adhesion", Number),
                ]),
            ),
        ]),
    ),
    may(
        "weight_factors",
        Tables(&[need("from", Text), need("factor", Number)]),
    ),
    may(
        "resistance_factors",
        Table(&[
            may("overturning", Number),
            may("sliding", Number),
            may("uplift", Number),
            may("bearing", Number),
        ]),
    ),
    may(
        "settlement",
        Table(&[
            need("service", Texts),
            need(
                "layers",
                Tables(&[
                    need("thickness", Number),
                    need("modulus", Number),
                    need("poisson", Number),
                    need("unit_weight", Number),
                    may(
                        "consolidation",
                        Table(&[
                            may("volume_compressibility", Number),
                            may(
                                "indices",
                                Table(&[
                                    need("compression", Number),
                                    need("recompression", Number),
                                    need("void_ratio", Number),
                                    may("preconsolidation", Number),
                                    may("overconsolidation_ratio", Number),
                                ]),
                            ),
                        ]),
                    ),
                ]),
            ),
        ]),
    ),
];

pub(in super::super) fn from_toml(table: &toml::Table) -> Result<Json, Failure> {
    read_block(table, FOUNDATIONS, "foundations")
}

pub(in super::super) fn write(
    out: &mut super::super::Out,
    foundations: &Json,
) -> Result<(), Failure> {
    write_block(out, foundations, FOUNDATIONS, "foundations")
}
