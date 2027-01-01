# MAMUT Engine (provisional name)

Final name and brand: **PENDING**.

Status: foundational decisions proposed, pending Jonathan's approval of the remaining items. Jonathan authorized **PUBLIC publication** of `Mamut1195/mamut-engine` on **2026-11-03** under the existing **AGPL-3.0-only** license.

Parent-verified snapshot on **2026-11-03**: the original repository is now the **PRIVATE** `Mamut1195/mamut-engine-private-archive-20261103`, preserving its PRs, issues, logs and branches. A different repository at the original `Mamut1195/mamut-engine` URL holds sanitized history and is now published **PUBLIC**. GitHub Actions remains disabled pending integration/review; this snapshot does not establish hosted CI success. Historical PRs, issues and commit SHAs from before the migration on 2026-11-03 must be consulted in the private archive, despite reuse of the original URL. See [repository identities and historical lookup](docs/REPOSITORY_HISTORY.md).

License: **AGPL-3.0-only** (text in [LICENSE](LICENSE)), with a **commercial license available from MAMPRO SAS** for those unable to comply with the AGPL. Recommended on 2026-10-08 and confirmed by Jonathan on 2026-10-15 (the Engine is not proprietary). Notice in [NOTICE](NOTICE). Copyright © MAMPRO SAS. Commercial license text: **PENDING** (ENG-GOV-004). Commercial licensing contact: MAMPRO SAS, <mampro.proyectos@gmail.com>.

When the commercial license is needed: [docs/COMMERCIAL_LICENSE.md](docs/COMMERCIAL_LICENSE.md).

- [ADR-001: foundational decisions](docs/adr/ADR-001-fundacionales.md)
- [ADR-002: linear algebra library selection](docs/adr/ADR-002-algebra-lineal.md)
- [ADR-003: native Python V1](docs/adr/ADR-003-python-v1.md) · [Ticket↔PR/issue reconciliation](docs/TICKETS_PRS.md)
- [Clean-room protocol](docs/CLEAN_ROOM.md)
- [Contribution guide](CONTRIBUTING.md)

Portable facade [engine-api](crates/engine-api/README.md): `run()` executes
linearStatic, pDelta, pDeltaCombinations, modal, responseSpectrum, timeHistory, harmonic, randomVibration, movingLoads, footfall, raft, stagedConstruction and pushover with canonical results/1 output,
input SHA-256 and cooperative cancellation. The limitations tracked in
[#78](https://github.com/Mamut1195/mamut-engine-private-archive-20261103/issues/78),
[#84](https://github.com/Mamut1195/mamut-engine-private-archive-20261103/issues/84),
[#85](https://github.com/Mamut1195/mamut-engine-private-archive-20261103/issues/85) and
[#86](https://github.com/Mamut1195/mamut-engine-private-archive-20261103/issues/86)
in the private archive are documented in the crate README.

## Use as a library

Nothing is published on crates.io or PyPI yet; install from Git. Replace `<commit>`
with a commit of `main`.

**Rust, only the parts you need.** Each crate can be a dependency on its own. Every
crate below except `engine-api` has `libm` as its only dependency outside the engine.

```toml
[dependencies]
engine-elements-shell = { git = "https://github.com/Mamut1195/mamut-engine", rev = "<commit>" }
```

| You need | Crate |
| --- | --- |
| Sparse and dense solvers, vibration modes | `engine-linalg` |
| One element | `engine-elements-truss`, `-frame`, `-frame3d`, `-spring`, `-shell` |
| Cables, nets, power lines, and trusses with large displacements | `engine-elements-cable` |
| Material and section laws | `engine-laws` |
| Reinforced concrete sections: strength, cracking, shear, torsion, struts and ties | `engine-design` |
| Steel members and masonry walls: buckling, strength by mode, openings, overturning | `engine-design` |
| Steel connections: bolts, welds, prying, base plates, splices, joints | `engine-connections` |
| Tanks, silos, and gravity dams | `engine-hydro` |
| Soil profiles and consolidation | `engine-geo` |
| Footings, rafts, piles, retaining walls, and settlement | `engine-geo` |
| Assembly and supports | `engine-model`, `engine-assembly`, `engine-loads` |
| Static, modal, spectrum, time history, P-Delta, buckling, pushover, wind and machine vibration | `engine-analysis` |
| Everything: models written with functions, or JSON input and output | `engine-api` |
| Models written in TOML | `engine-toml` |

`engine-api` builds and runs a model with functions:

```rust
use engine_api::Structure;

let mut s = Structure::plane();
s.node(1, [0.0, 0.0, 0.0]).node(2, [4.0, 0.0, 0.0]);
s.material("steel", &[("E", 200e9)]);
s.section("beam", &[("A", 0.01), ("I", 8e-5)]);
s.member(1, [1, 2], "beam", "steel");
s.fixed(1);
s.node_load("Q", 2, [0.0, -12e3, 0.0, 0.0, 0.0, 0.0]);
let results = s.static_linear()?;
let deflection = results.case("Q").and_then(|c| c.node(2)).map(|n| n.uy());
```

**Python.** Building from Git needs Rust.

```bash
pip install "mamut-engine @ git+https://github.com/Mamut1195/mamut-engine@<commit>#subdirectory=bindings/python"
```

The same model has the same function names:

```python
import mamut_engine as me

s = me.Structure(dim=2)
s.node(1, (0, 0))
s.node(2, (4, 0))
s.material("steel", E=200e9)
s.section("beam", A=0.01, I=8e-5)
s.member(1, (1, 2), "beam", "steel")
s.fixed(1)
s.node_load("Q", 2, fy=-12e3)
deflection = s.static_linear().case("Q").node(2).uy
```

**Files, from the command line, Rust, or Python.** A model can also be a JSON or a TOML file. The three
give the same result:

```bash
mamut-engine run --input frame.toml        # or frame.json, or - for standard input
```

```rust
let json = engine_toml::toml_to_json(&std::fs::read_to_string("frame.toml")?)?;
let results = engine_api::run(&json, &engine_api::CancelToken::new(), |_| {});
```

```python
results = me.run(me.Model.from_toml(Path("frame.toml").read_text()))
```

**Units.** `Structure` uses SI unless you choose another system. Inputs and results are
then in that system, and the engine still computes in SI:

| Python | Rust `UnitSystem` | Force | Length | Stress | Mass |
| --- | --- | --- | --- | --- | --- |
| `"SI"` | `Si` | N | m | Pa | kg |
| `"kN-m"` | `KilonewtonMeter` | kN | m | kPa | t |
| `"N-mm"` | `NewtonMillimeter` | N | mm | MPa | t |
| `"tonf-m"` | `TonneForceMeter` | tonf | m | tonf/m² | tonf·s²/m |
| `"kip-in"` | `KipInch` | kip | in | ksi | kip·s²/in |

A value can also carry its own unit. A unit of another quantity is an error:

```python
s = me.Structure(dim=2, units="kN-m")
s.material("steel", E="200 GPa")           # E="200 kN" raises InvalidInputError
s.section("beam", A=0.01, I="8000 cm4")
```

In Rust: `Structure::plane().with_units(units)` and `units.read("200 GPa", Dimension::STRESS)?`.
JSON and TOML are always in SI. Every input, including those two, warns about values that
suggest a unit mistake, such as E in MPa or a displacement larger than the structure.

`Structure` also runs `modal`, `response_spectrum`, `time_history`, `harmonic` (machines),
`random_vibration` (gusts of wind), `moving_loads`, `footfall`, `p_delta`, `buckling`, `raft`
(slabs that lift from layered ground), `staged_construction` (stages, creep, and tendons), `static_nonlinear`, and
`pushover`, this one with cracked concrete and yielded steel (`fiber_section`, `fiber_member`); its `run`
accepts any entry of the `engine-input/1` schema. `me.run` still takes a `dict` or JSON.

Parts that work without a model: `mamut_engine.elements`, `.materials`, `.sections`, `.shear`,
`.member`, `.slabs`, `.struts`, `.soils`, `.vibration` (spectra of records, comfort, and fatigue),
`.linalg`, and `.units`. Whole areas work without one too, each with a typed `run` that takes and
gives any system of `units`: `.piles`, `.steel`, `.connections`, `.concrete`, `.masonry`,
`.retaining_walls`, `.sheet_walls`, `.slopes`, `.liquefaction`, `.site_response`, `.tanks`,
`.composite_beams`, `.silos`, `.dams`, `.solids`, `.cables`, and `.power_lines`. They come in the same package, with
[an example of each](bindings/python/docs/GUIA_USUARIO.md#áreas-sin-estructura).

```python
from mamut_engine import elements, materials

k = elements.frame2d(E=200e9, A=0.01, I=8e-5).stiffness([(0, 0), (4, 0)])
stresses = materials.steel_bilinear(E=200e9, fy=420e6, b=0.01).path([0.004, -0.004])
```

**Concrete sections.** `sections` compares axial force and two moments with what a section of
any shape resists, and gives its stresses and crack widths under service loads. `shear` does the
same for shear and torsion. The engine names no code: material curves, strain limits, and
reduction factors are yours. These values are only an example:

```python
from mamut_engine import sections

size = {"width": 0.4, "height": 0.6}
column = sections.Section(
    sections.rectangle(**size), sections.concrete_block(stress=25e6, depth_ratio=0.8),
).with_bars(
    sections.rectangle_bars(**size, cover=0.06, along_width=3, along_height=4, area=500e-6),
    sections.steel(E=200e9, fy=420e6))
strength = column.strength(crushing=0.003)
ratio = strength.utilization((-1.5e6, 60e3, 150e3))   # N, My, Mz; up to 1 it resists
```

`with_region` puts another concrete in part of the section, and another `with_bars` adds bars of
another steel. The same in Rust is `engine_design::section` and `engine_design::shear`. In JSON
and TOML it is the method `concreteSections`
([example](crates/engine-api/fixtures/input/valid/concrete-sections.json)).

**Retaining walls.** The method `retainingWalls` checks walls with their soil, without a structure:
cantilever, gravity, counterfort, tied, reinforced soil, and basement walls. It gives their stability and the forces
of their sections, in `results.retaining_walls` and `results.propped_walls`
([cantilever](crates/engine-api/fixtures/input/valid/retaining-walls.json),
[others](crates/engine-api/fixtures/input/valid/gravity-walls.json)).

**Steel connections.** The method `connections` checks pieces of steel connections and base plates,
without a structure: groups of bolts and welds, prying, yield lines, block shear, gussets, splices,
panel zones, and joints by components. Each piece takes many actions and says which one governs, in
`results.connections` ([example](crates/engine-api/fixtures/input/valid/connections.json)).

`Structure.connection_design` puts these pieces at the nodes of a structure and loads them with the forces
at the face of a member, or with the reactions
([example](crates/engine-api/fixtures/input/valid/connection-design.json)). A joint can also give its stiffness
back to the analysis ([example](crates/engine-api/fixtures/input/valid/semi-rigid.json)).

**Cables.** The method `cableNetwork` solves guyed masts, cable nets, and shallow trusses with large
displacements, follows them past their limit points, and finds the shape of a net
([example](crates/engine-api/fixtures/input/valid/cable-network.json)). `powerLines` gives the tension
and sag of conductors with ice, wind, temperature, and strings that swing
([example](crates/engine-api/fixtures/input/valid/power-lines.json)).

**Composite beams.** The method `compositeBeams` bends a slab and a steel beam, or two timbers, whose
connectors slip and can yield, in one or more spans, and gives the deflection, the forces of each part,
and the slip in `results.composite_beams`
([example](crates/engine-api/fixtures/input/valid/composite-beams.json)). The sections of
`concreteSections` and `Structure.concrete_design` take steel profiles, encased, filled, or under a slab,
with full or partial connection
([example](crates/engine-api/fixtures/input/valid/composite-sections.json)).

**Tanks, silos, and dams.** Three methods without a structure.
[`tanks`](crates/engine-api/fixtures/input/valid/tanks.json) solves cylindrical walls, pressures of
cells, flotation, and the liquid in an earthquake, also in elevated tanks.
[`silos`](crates/engine-api/fixtures/input/valid/silos.json) gives the pressures on a bin and its
hopper. [`gravityDams`](crates/engine-api/fixtures/input/valid/gravity-dams.json) compares sections
of gravity dams with the limits that you give, and says which combination governs.

**Masonry.** The method `masonry` checks a whole house or building of masonry, without a structure: it
shares the lateral load of each story among its walls, solid or with openings, and compares every pier
with its modes of failure, plain, reinforced, or confined. It also has walls alone, infills of frames, and
walls that bend, arch, or overturn out of their plane, in `results.masonry`
([example](crates/engine-api/fixtures/input/valid/masonry.json)).
`Structure.masonry_design` compares the walls, piers, spandrels, and infills of a structure, made of
members or shells, with the forces of its analysis
([example](crates/engine-api/fixtures/input/valid/masonry-design.json)), and gives the forces of the
concrete ties of a confined wall once its masonry cracks
([example](crates/engine-api/fixtures/input/valid/masonry-confinement.json)), also of those that several
walls share ([example](crates/engine-api/fixtures/input/valid/masonry-shared-ties.json)).

**Steel members.** The method `steelMembers` gives the properties of steel profiles, the loads that
buckle a member, and its strength under given forces, and takes the lightest profile that resists.
The curves, limits, and factors are those of your rules
([example](crates/engine-api/fixtures/input/valid/steel-members.json)). `Structure.steel_design`
does it for the members of a structure, in every station and combination that you name
([example](crates/engine-api/fixtures/input/valid/steel-design.json)).
`Structure.load_envelope` gives the greatest and least value of every response over some combinations,
its cause, and what acts with it ([example](crates/engine-api/fixtures/input/valid/load-envelopes.json)).

**Ground without a structure.** Each of these methods compares several procedures in one run:
`slopes`, the stability of slopes by limit equilibrium, with the search of the critical circle
([example](crates/engine-api/fixtures/input/valid/slopes.json)), also with
[nails and geogrids](crates/engine-api/fixtures/input/valid/reinforced-slopes.json), and the states of an
[earth dam](crates/engine-api/fixtures/input/valid/earth-dam.json), with rapid drawdown; `liquefaction`, from SPT, CPT, or
shear wave velocity ([example](crates/engine-api/fixtures/input/valid/liquefaction.json));
`sheetWalls`, embedded walls by limit equilibrium and on springs by stages
([example](crates/engine-api/fixtures/input/valid/sheet-walls.json)); and `siteResponse`, layers of
soil shaken from the rock ([example](crates/engine-api/fixtures/input/valid/site-response.json)).

**Piles.** The method `piles` finds the capacity, drag force, settlement, and lateral response of
single piles, and the forces of each pile and of the cap in a group, in `results.piles` and
`results.pile_groups` ([example](crates/engine-api/fixtures/input/valid/piles.json)). With
`foundations.piles` the groups stand under the supports of a structure, and `concrete` in a group
compares its piles and its cap with their sections
([example](crates/engine-api/fixtures/input/valid/pile-foundations.json)). `foundations` also gives the
bearing of a footing on two layers, its pull-out, and the springs and flexibility of its ground
([example](crates/engine-api/fixtures/input/valid/tower-foundations.json)).

**Footings without a structure.** The method `footings` takes the forces of the columns, each with how
far an earthquake swings it if it does, and does the checks of `foundations` and of the footings of
`concrete_design` ([example](crates/engine-api/fixtures/input/valid/footings.json)).

**Dams, massive concrete, and ground.** The method `solids` divides a body into finite elements, in the
plane, of revolution, or in space, and solves seepage, heat of hydration, and stresses on the same
mesh. Stages of loads take the pore pressures and temperatures by name, and a strength reduction
gives the safety factor of a slope. Results are in `results.solids`
([example](crates/engine-api/fixtures/input/valid/solids.json)).

`Structure.concrete_design` compares sections with the beams and columns of a structure, in every
station and combination that you name, and `results.concrete_members` has the worst place of each
one ([example](crates/engine-api/fixtures/input/valid/concrete-design.json)). It also chooses bars
and stirrups among the options that you give, adds the moments of slender columns, and calculates
the deflection of cracked beams
([example](crates/engine-api/fixtures/input/valid/concrete-reinforcement.json)).
