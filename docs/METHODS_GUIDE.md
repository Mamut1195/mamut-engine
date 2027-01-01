# Implementing a method in Rust · ENG-CORE-011

This guide takes a mathematical method sheet to a reviewable implementation.
The current contract governs: it is not changed to accommodate a method. Work
from the worktree root, offline, with provisioned tools and dependencies.
The [clean-room protocol](CLEAN_ROOM.md) is mandatory; this guide does not replace it.

## 1. Prepare the session and choose the contract

Read, in this order:

1. [CLEAN_ROOM.md](CLEAN_ROOM.md), especially §§3–5, 7, 8 and 10, and
   [provenance/TEMPLATE.md](../provenance/TEMPLATE.md).
2. [engine-core](../crates/engine-core/src/lib.rs): `Real = f64`, `EResult`,
   `EngineError`, `ContractId`; [catalog](../crates/engine-core/src/catalog.rs)
   and [scalar functions](../crates/engine-core/src/math.rs).
3. [traits](../crates/engine-contracts/src/traits.rs),
   [interchange types](../crates/engine-contracts/src/types.rs) and
   [ENG-CORE-007 conformance](../crates/engine-contracts/src/conformance.rs).
4. [engine-laws](../crates/engine-laws/src/lib.rs), its modules and tests.
   Review what exists before choosing a law: parameterizing an existing
   law does not constitute a new method.
5. [ENG-CORE-009 benchmarks](../crates/engine-validation/README.md),
   [fixture/1 schema](../crates/engine-validation/schemas/fixture-1.json) and
   [determinism](DETERMINISM.md).

Record the specifier/implementer role and local sources consulted.
If exposure to prohibited sources or reports occurred, do not implement: apply
the protocol's role restrictions. Sibling repositories are not inspected.
Sources are original derivations or published theory supplied locally
with a verifiable citation; do not invent pages, equations or results.

Configure the session (the environment provides a dedicated `$CARGO_TARGET_DIR`):

```sh
export PATH=$HOME/.rustup/toolchains/stable-x86_64-unknown-linux-gnu/bin:$PATH
: "${CARGO_TARGET_DIR:?Configura el directorio de compilación autorizado}"
export CARGO_TARGET_DIR
export CARGO_NET_OFFLINE=true
export PIP_NO_INDEX=1
rustc --version  # toolchain del ticket: 1.99.0
git status --short
```

## 2. Write the method sheet before the code

Copy [FICHA_METODO.md](plantillas/FICHA_METODO.md) and complete assumptions,
numbered equations, tangent derivation, citation of each source,
units, signs, physical and numerical domain, history and analytical cases.
Do not copy published tables, figures or listings. Evaluate the formulas
yourself to establish expected values **before** executing the method.

For `uniaxial/1`, the specific contract is:

| Aspect | Obligation |
| --- | --- |
| Input | Dimensionless **total** strain; positive stress in tension. If representing a spring: relative displacement in m and force in N, declared by the kind. |
| Output | `UniaxialResponse { stress, tangent, trial_state }`; tangent dσ/dε in Pa (or N/m), all finite. |
| State | Exact `state_len()`; flat, finite initial and trial histories. Document component order/units. |
| Ownership | `respond(&self, strain, committed)` does not mutate the object or history. The caller accepts with `committed = response.trial_state`; discarding a trial is equivalent to rollback. |
| Repetition | Identical inputs produce the same response; repeating an accepted strain reproduces its stress. |
| Origin | `initial_tangent()` matches `respond(0, initial_state).tangent`. |
| Identity | `ContractId::new("uniaxial", 1, 0)` and a stable kind of its own; method semantic version independent of the contract. |
| Errors | `ENG-E-0008`: NaN, infinities or overflow; `ENG-E-0010`: invalid parameters, sizes or ranges. Messages with quantity and units. |

A section method uses `SectionLaw` and `check_section_law`; an element uses
`Element`/`ElementFactory` and `check_element`/`check_element_factory`; an analysis uses
`AnalysisMethod`, `SystemView` and their checkers. Their sizes, units and
conventions come from the specific trait, rather than the uniaxial table.

## 3. Create the module and expose it like existing ones

The usual choice for another law is an `engine-laws` module; it does not need
another crate or manifest changes. Copy
[modulo_uniaxial.rs.tpl](plantillas/modulo_uniaxial.rs.tpl) to
`crates/engine-laws/src/uniaxial/mi_metodo.rs`, replace names, parameters
and the pending response with the method sheet equations. The template
stops with `ENG-E-0013`: it is not a validated law and must not be published incomplete.

Keep validated private parameters, a fallible constructor, `Params`, a typed
`UniaxialFactory` factory and a `LawDescriptor` constant. Reuse the private
`finite`, `positive` and `vector` validators from `engine-laws`. Validate length before
indexing and all outputs/intermediates susceptible to overflow.
Document the public API in English; the library requires `missing_docs`.
Do not add `unsafe`, `unwrap`, `expect`, `panic!`, global state, I/O or threads.
Invoke scalar functions through `engine_core::math`; preserve the
operation/reduction order of existing methods.

Expose `mod mi_metodo; pub use mi_metodo::{...};` from `uniaxial.rs` and update
the `lib.rs` documentation. This publishes the law in Rust: descriptor, factory and
public exports. To accept it in `engine-input/1`, add one entry to `LAWS` in
`crates/engine-api/src/extensions.rs` and its `kind` to the schema; `capabilities`
reads that table. Member elements work the same way through `MEMBER_ELEMENTS` in
`crates/engine-api/src/run.rs`. The TOML input keeps its own lists. An API
extension requires its own explicit contract and validation.

If a contract requires another crate, first justify that separation; use the workspace
edition, license and minimum version, existing internal dependencies and
`#![forbid(unsafe_code)]` at the root. Only then adapt manifests and lock.

## 4. Conformance and analytical benchmark

Copy [conformidad.rs.tpl](plantillas/conformidad.rs.tpl) and
[fixture_uniaxial.rs.tpl](plantillas/fixture_uniaxial.rs.tpl) to `engine-laws/tests/`.
Complete import/constructor names and cases from the method sheet.
The template's empty table intentionally fails: it prevents vacuous validation.

Run `check_uniaxial_law(&law, &samples, h)` and require zero diagnostics.
The kit explicitly commits history between samples and compares the tangent with
a central difference at fixed committed history, with relative error < 1e-6.
Choose `h` within the limits published in `conformance.rs`, with an appropriate
scale and samples whose ε ± h interval is smooth. At corners or yielding,
test the one-sided convention separately, without central FD crossing branches.
Do not relax the kit to make an implementation pass.

Add negatives for each parameter/range, NaN/±∞ in inputs and history,
incorrect lengths and overflow, checking catalog codes.
Check factory/descriptor/object, `Send + Sync`, purity and state ownership.
The kit checks contract and consistency; an error shared by stress and
tangent can pass. Therefore, the benchmark uses independent analytical expected values.

The typed uniaxial fixture contains `source`, citation, SI parameters, inputs,
expected values and justified tolerance; it runs as a native test of the law.
It is not `fixture/1`: ENG-CORE-009 requires `engine-input/1 → results/1` through
`Target`, and the current API does not expose these nonlinear laws. Do not fabricate
JSON that the runner cannot execute or add another case to the existing closed
inventory of five JSON files. When the method is accessible through the API, use
[fixture_api.json.tpl](plantillas/fixture_api.json.tpl), complete the actual
input and JSON Pointers and run it with the native ENG-CORE-009 runner.
That format requires `source.kind` and a citation, and compares with
`|actual−esperado| ≤ max(absolute, relative·|esperado|)`; an override requires
justification. Do not change tolerances based on outputs from other engines.

<a id="5-piloto-reproducible-elasticidad-cúbica"></a>

## 5. Reproducible pilot: cubic elasticity

Original method sheet: Codex gpt-6.1-sol high, *Conservative cubic elasticity*,
2026-10-20, this section, equations (1)–(3) and the following table.
No external sources were consulted. Before the pilot, `Elastic`,
`MultilinearElastic` and `SteelBilinearKinematic` existed; the multilinear law already represents
bilinear curves, and the kinematic law allows perfect plasticity with b = 0.
None represents exactly a smooth cubic curve with C > 0.

An original energy density (Pa = J/m³), without history, is proposed:

```text
(1) W(ε) = E ε²/2 + C ε⁴/4,       E > 0, C ≥ 0, ambos en Pa.
(2) σ(ε) = dW/dε = Eε + Cε³,       σ positiva en tracción.
(3) K(ε) = dσ/dε = E + 3Cε² > 0,  K(0) = E.
```

W is even, nonnegative and strictly convex; σ is odd. Unloading follows
the same curve and work over a closed cycle is zero. This is a
local 1D elastic idealization, without plasticity, damage or universal physical validity
at large strains. Initial/committed/trial history: zero length.
C = 0 recovers the linear law as a limit, without replacing its implementation.

Implementation determined by the method sheet: `q = (C·ε)·ε`, `σ = (E+q)·ε`,
`K = E+3q`. Every product/sum must be finite; overflow returns
`ENG-E-0008`. Forming ε² before multiplying by C is avoided so that C = 0
allows large strains when the response remains representable.
Ordinary f64 rounding/underflow is accepted; relative accuracy of terms
below the number's resolution is not certified.

Original analytical benchmark with E = 8 Pa, C = 16 Pa. Substituting binary
fractions into (2)–(3) gives, before running the implementation:

| Total ε | σ (Pa) | K (Pa) |
| --- | --- | --- |
| 0 | 0 | 8 |
| 1/4 | 9/4 | 11 |
| 1/2 | 6 | 20 |
| 1 | 24 | 56 |
| 1/2 (unloading) | 6 | 20 |
| 0 (unloading) | 0 | 8 |
| −1/4 | −9/4 | 11 |
| −1/2 | −6 | 20 |
| −1 | −24 | 56 |
| 0 (closure) | 0 | 8 |

An absolute floor of 1e-12 Pa and a relative tolerance of 1e-12 are used: allowance for f64 rounding
of a few operations; they do not come from external calibration. For FD, h = 1e-6:
the central truncation error is exactly C h² = 1,6e-11 Pa.

Application of steps 1–4: the method sheet above written first; module
[`cubic_elastic.rs`](../crates/engine-laws/src/uniaxial/cubic_elastic.rs),
kind `elastic.cubic`, version 0.1.0, contract `uniaxial/1`, `CubicElasticParams`,
`CubicElasticFactory`, descriptor `CUBIC_ELASTIC` and public exports.
The test [`cubic_elastic.rs`](../crates/engine-laws/tests/cubic_elastic.rs)
instantiates the kit and runs the native table with source/citation, plus negatives,
purity, symmetry and the linear limit. It requires no solver, API or new dependencies.

```sh
cargo test --offline -p engine-laws --test cubic_elastic
```

Full evidence and review status are in
[ENG-CORE-011](../provenance/ENG-CORE-011.md). The pilot verifies this guide in
the same authoring session; independent J4 review remains pending.

## 6. Close and review

Complete [PROVENANCE.md](plantillas/PROVENANCE.md), add CHANGELOG and apply the
[review checklist](plantillas/REVISION.md). For an AI, start with the
[restricted prompt](plantillas/PROMPT_IA.md). Keep changes uncommitted.

Run all checks from the root:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --offline -- -D warnings
cargo test --workspace --offline
RUSTDOCFLAGS='-D warnings' cargo doc --no-deps --workspace --offline
cargo check --workspace --offline --target wasm32-unknown-unknown
bash clean-room/check.sh origin/main
```

The clean-room checker includes only files known to Git: to cover
new files without altering the real index, use a temporary index under
`$CARGO_TARGET_DIR`, initialized with `git read-tree HEAD`, add the deliverable
paths there and repeat the command with `GIT_INDEX_FILE` pointing to that index.
If `.git` objects are read-only, also configure
`GIT_OBJECT_DIRECTORY` under `$CARGO_TARGET_DIR` and
`GIT_ALTERNATE_OBJECT_DIRECTORIES` with the output of
`git rev-parse --path-format=absolute --git-path objects` obtained before
exporting that configuration. New objects are then temporary too.
Retain logs and do not change lists or workflows to evade a check.

Also verify all 16 hashes against the DETERMINISM.md table, with
`MAMUT_ENGINE_GIT_COMMIT` unset, the `determinism_native` and
`determinism_wasm` examples, and `scripts/check-determinism.mjs`; run native/wasm and
debug/release as described in that document. Save outputs under
`$CARGO_TARGET_DIR`; the hash table is not regenerated to accept differences.
`cargo check` wasm only checks compilation; it does not establish wasm execution of the
pilot. Report native execution, comparison across targets and pending work separately.

## 7. CLI, Python and WASM boundaries: MAM-835 / ENG-SFC-010

The following capabilities execute with `engine-input/1` through the same
`engine_api::run` function. CLI retains its workflow envelope and places the
result in `engineResults[0]`; Python `run(...).to_json()` and WASM `run(...)`
return the canonical `results/1` document. Added fields are optional:
previous inputs retain their bytes and the 16 hashes published in
[DETERMINISM.md](DETERMINISM.md). The `target` provenance still identifies
the compilation target: complete document equality across surfaces
is verified by compiling them for the same target, including the WASM function on
native. `target` is not removed from results to simulate equality between
binaries for different targets.

The `nonlinearStatic`, `soilProfile` and `consolidation1d` methods are listed as
`Experimental` in `capabilities` and registry descriptors until
ENG-VAL-006 covers their validation (Jonathan's decision via J0 2026-10-20).
To execute them, add `"options": {"allow_experimental": true}` at the root
of the `engine-input/1` document, alongside `analyses`; not inside the analysis
options. Without this explicit opt-in, `run` returns `invalid`
(`API-E-INPUT`, exit 2). SFC-010 fixtures for these methods already include it.
Fixture sources, analytical solutions and tolerances
are in [ENG-SFC-010](../provenance/ENG-SFC-010.md). The numerical core is unchanged
and no section plasticity is added.

### 7.1. Winkler and end releases

In `model.members[]`, select `element: "frame2d.winkler"` and add
`"winkler": {"k": 10}`. For `frame3d.winkler`, use
`"winkler": {"ky": 10, "kz": 20}` and the usual 3D orientation. Stiffnesses
are N/m² per beam length, in local transverse directions.
The foundation is bilateral, linear, without additional mass. Euler
section/material properties and existing `rho` and orientation requirements are retained.
Existing factories also accept these stiffnesses among the scalar
section/law parameters; do not duplicate a property inside and outside `winkler`.

`frame2d.euler_elastic` beams accept boolean `release_i` and `release_j`
that release each end's local z moment. In 3D, the fields are arrays of
three booleans `[T, My, Mz]`, always local. They do not release translations.
Released nodal rotations become disconnected: restrain them or connect them to
other elements to avoid a mechanism. Uniform loads and recovered internal
rotations use the existing condensation. Winkler does not support these
releases: `API-E-SFC-OPTIONS` is returned, without substituting the element.

`model.member_beds` asks for what that ground does, taking several members as one foundation beam. It is
data of the model and changes nothing in it:

```toml
[[member_beds]]
  id = "beam"
  members = [1, 2, 3, 4]
  width = 1.2        # m, of the contact; without it there is no pressure
  stations = 5       # along each member, both ends included
```

Every case, combination, spectrum, history, stage, and pair of extremes then has `member_ground`, with
the `force` of the ground on the members, its `moment` about the point `about`, which is their middle,
and at each station the `load` along local y and z, N/m. With `width` there is also a `pressure`,
positive where the ground pushes, with its `max` and `min` among the stations; `toward` is the direction
of the ground, down unless given. With the reactions and the loads, the force and the moment balance. In
the extremes of a spectrum each value is combined between modes by itself, so they do not act together.
In `load_envelopes` it has the peaks of the force, the moment, and the pressure. The ground also pulls:
a negative `min` where the loads act together gives `API-W-GROUND-TENSION`. `max` and `min` are those of
the stations: between them the load may be a little larger, so ask for more, up to 101, or divide the
beam.

With `compression_only = true` the ground does not pull, and the beam comes off it. It needs
`nonlinearStatic`, with the loads that act together in one case, their weight too. It acts along the local
axis nearest to `toward`; the ground of the other axis still pushes and pulls. `contact` is the part of
the length that presses the ground. Divide the beam at least at the loads: inside a member the contact
ends where its cubic comes off, not at a node, but one member cannot follow a beam that bends much. If
the whole beam lifts, there is no equilibrium.
[Example](../crates/engine-api/fixtures/input/valid/member-beds.json). Derivation:
[ENG-GEO-020](../provenance/ENG-GEO-020.md) and [ENG-GEO-030](../provenance/ENG-GEO-030.md).

Complete examples:
[Winkler 2D](../crates/engine-api/fixtures/input/valid/sfc010-winkler2d.json),
[Winkler 3D](../crates/engine-api/fixtures/input/valid/sfc010-winkler3d.json),
[2D releases](../crates/engine-api/fixtures/input/valid/sfc010-release2d.json),
[3D releases](../crates/engine-api/fixtures/input/valid/sfc010-release3d.json).
The constant solution `v=q/k` exactly satisfies the
Winkler–Hetényi equation `EI v''''+kv=q` and belongs to the element's Hermite space.

`spring_i` and `spring_j` put a joint of some stiffness between the node, or its rigid arm, and the end
of an elastic frame: `{ mz = 4e7 }`, in N·m/rad about the local axes, with `t` and `my` too in 3D. An
axis without a value is rigid, and one cannot also have a release. They work also with P-Delta,
buckling, and mass, but not with hinges, with `second_order`, or on a member of `stagedConstruction`
with a tendon or a material that ages. Derivation: [ENG-CNX-002](../provenance/ENG-CNX-002.md).

### 7.2. Springs and uniaxial laws

The optional `model.springs` collection does not require a section. Each spring declares
`id`, `nodes`, `kind` and a local `dof`. One node connects to ground; two distinct
nodes connect to each other and may have coincident coordinates. IDs
share a namespace with `model.members`. Each spring represents a single DOF;
independent springs require separate objects.

```json
{"id": 21, "nodes": [1, 2], "kind": "spring.linear", "dof": "Ux", "k": 200}
```

`spring.linear` requires `k` ≥ 0 and does not accept `law`; `spring.nonlinear` requires a
`law` reference and does not accept `k`. Axes are global if both orientation
fields are omitted. `direction: [x,y,z]` selects the local Ux axis; `rotation`
is a 3×3 matrix whose rows are orthonormal local axes. They are mutually exclusive.
The existing constructor checks dimension, axes and required global DOFs.
No direction is inferred from coordinates.

Laws are declared in `model.laws` with the usual `name` and `parameters`, plus
an optional `kind`:

| Kind | Parameters | Response |
| --- | --- | --- |
| `elastic` | `E` | `F=Eδ` |
| `steel.bilinear_kinematic` | `E`, `fy`, `b` | Post-yield slope `bE`, `0≤b<1`; history `[δp,α]` and kinematic unloading |
| `multilinear_elastic` | `parameters: []`; `points: [[δ,F],...]`; optional `mode` | Increasing table containing `[0,0]`, nonnegative slopes, extrapolation with the end segment |
| `concrete.parabolic` | `fc`, `ec0`, `fcu`, `ecu` | Positive magnitudes. Parabola up to `fc` at `ec0`, line down to `fcu` at `ecu`, no tension; unloads with slope `2fc/ec0` |
| `elastic.cubic` | `E`, `C` | `F=Eδ+Cδ³`, `E>0`, `C≥0` |
| `elastic_plastic` | `E`; optional `positive`, `negative` | `F=E(δ−δp)` up to a limit on each side, as magnitudes; beyond it the force stays and `δp` grows |

`mode` values are `both` (default), `compression_only` and
`tension_only`. Points are not mirrored and symmetry is not assumed. In springs the law
is interpreted directly as force–displacement: δ in m, F in N and E as
stiffness in N/m. For rotations it is interpreted as moment–rotation in N·m/rad. Stress–strain
curves are not automatically converted or multiplied by area/length.
Nonlinear laws connect only to `spring.nonlinear` and to the fibers of a section
(section 7.3.1), where they are stress–strain curves; an elastic beam with that reference returns `ENG-E-0013`.

Linear springs are supported in every analysis of members. They have no mass and no
geometric stiffness: the distance between their nodes adds no second-order moment.
Dynamic analyses need the translations along the studied directions in every node, also
in one that only holds springs. Nonlinear springs require `nonlinearStatic`, `pushover`, or
`timeHistory` with `nonlinear`; other analyses return `ENG-E-0013`. Output identities appear in
`members`: empty `section`, law reference if present and `end_dofs` with the
recovery labels. For a grounded spring the moving end is called `j`. Python tables
group springs by kind and labels to preserve their widths and units.

A hysteretic damper is a `spring.nonlinear` with a `steel.bilinear_kinematic` law, whose `E` is then its
stiffness, `fy` its force, and `b` its hardening; `yielding_spring` of Python and Rust writes both.

Ground is a `spring.nonlinear` with `elastic_plastic`, with a different capacity in each sense and elastic
unloading. Without a limit that side is elastic. With `positive` or `negative` equal to zero, that side
lets go without force and leaves no gap: a footing along `Uz` with `positive: 0` lifts, and with
`negative` as its bearing force it sinks and keeps what it sank. Springs of one node act alone, without
interaction between them. `limited_spring` of Python and Rust writes both. Example:
[building on ground that lifts](../crates/engine-api/fixtures/input/valid/pushover-angle.json).

Examples: [linear series](../crates/engine-api/fixtures/input/valid/sfc010-spring-series.json),
[3D springs](../crates/engine-api/fixtures/input/valid/sfc010-spring3d.json),
[multilinear](../crates/engine-api/fixtures/input/valid/sfc010-multilinear.json),
[cubic](../crates/engine-api/fixtures/input/valid/sfc010-cubic.json) and
[steel with unloading/reversal](../crates/engine-api/fixtures/input/valid/sfc010-steel.json).

### 7.2.1. Walls and slabs

The optional `model.shells` collection holds elements of three or four nodes with membrane,
bending and shear. It needs no section:

```json
{"id": 31, "nodes": [1, 2, 6, 5], "thickness": 0.2, "law": "concrete", "axis": [1, 0, 0]}
```

Nodes are D3 with six DOFs, in order around a convex quadrilateral or a triangle; the normal z
follows the right-hand rule. The law is `elastic` with `E` and `G`, the same one a 3D frame uses,
and nu = E/(2G) − 1. `axis` is a global direction whose projection is local x; without it,
local x joins the middles of sides 4-1 and 2-3, or follows side 1-2 of a triangle. IDs share a namespace with
`model.members`. Beams and shells that share nodes work together.

`cases[].surface_loads` takes `{"shell": 31, "force_per_area": [0, 0, -5000]}` in N/m² and
global axes. `cases[].self_weight` adds the weight of members and shells: `[0, 0, -9.80665]`,
in m/s². Mass comes from nodes or from load cases, which may include that weight.

Results are in `shells` of each case and combination: `[Nx, Ny, Nxy, Mx, My, Mxy, Vx, Vy]`
per meter at the center and at the corners. Tension is positive, and a positive moment
stretches the face of the +z normal: a slab with z up and a downward load has negative
moments at midspan. Corner values of neighboring elements differ; the difference shrinks
with the mesh.

Every analysis of members accepts shells. In `pushover`, `nonlinearStatic`, and `timeHistory` with `nonlinear` they stay elastic
beside the nonlinear members, unless their section is `reinforced` ([below](#7615-walls-and-slabs-up-to-damage)). In `pDelta` the shell results are in the `pDelta` combination, and in `pDeltaCombinations` in each one. Triangles are for irregular
plans, openings, and changes of mesh size; they mix with quadrilaterals that share their nodes
([ENG-ELM-012](../provenance/ENG-ELM-012.md)). Along a free edge with torsion use quadrilaterals:
the first row of triangles shows bending moments that do not exist, up to twice the torsion, with any
mesh size. Where a side of triangles rests on supports that hold it in its plane, such as the base of a wall,
restrain the rotation about its normal too: without it the membrane forces next to the supports are wrong
with any mesh. Model slender beams with frames: a thin strip meshed with trapezoids is too
stiff. Example: [wall and slab](../crates/engine-api/fixtures/input/valid/shell-wall-slab.json).

**Moments at supports.** A quadrilateral bends evenly along each of its directions, so at a support or at
the face of a column it repeats the moment of its middle, which is too low until the mesh is fine.
`model.edge_moments` corrects it with the shear, as equilibrium asks, `∂Mx/∂x + ∂Mxy/∂y = Vx`:

```json
"edge_moments": [{"shells": [31, 32, 33, 34]}]
```

Each entry is a wall or slab whose shells continue one another; give another one to each side of a wall that
divides a slab. Only the bending moments at the corners change, in every case, combination, and mode of a
spectrum before they are combined, and `concrete_design.slabs` takes them. Triangles keep theirs, and the
correction follows skewed quadrilaterals by their middle lines. A cantilever of four elements has the
exact moment at its support instead of 7/8 of it. At a point support the moment has no limit and grows
with the mesh, as without the correction. In `stagedConstruction` each change of the moments is corrected with
the shells that exist then, so a new pour without load does not change those of its neighbours. From Rust and Python, `Structure.edge_moments(shells)`.
Derivation: [ENG-ANL-024](../provenance/ENG-ANL-024.md).

`cases[].pressure_loads` pushes shells with water or soil, along the local +z of each one:

```json
{"shells": [31, 32], "level": 2.2, "unit_weight": 9806.65, "pressure": 0}
```

The pressure is `pressure + unit_weight · (level − Z)` below the global height `level` and
zero above it. The level may cut a shell. Negative values push along −z.

`cases[].varying_loads` takes one value per node of a shell, as `pressure` along its local +z or as a
global `force_per_area`, and `cases[].edge_loads` loads one side, linear between its two nodes:

```json
{"shell": 31, "pressure": [-4000, -3000, -3500, -5000]}
{"shell": 31, "nodes": [2, 6], "force_per_length": [[0, 0, -3000], [0, 0, -1500]]}
```

Give in-plane loads on triangles as `edge_loads`, not as nodal forces: their sides bend, and without the
moments that this load adds the forces near it are wrong by up to a fourth with any mesh.

`cases[].shell_temperatures` heats shells, `delta_t_kelvin` at the middle between their faces and
`gradient_kelvin_per_m` more per meter along local z. A free shell deforms without forces, and a held one
may buckle, also in `pDeltaCombinations` and `buckling.linear`:

```json
{"shells": [31, 32], "delta_t_kelvin": 18, "gradient_kelvin_per_m": 60, "alpha_per_kelvin": 1e-5}
```

`nonlinearStatic`, `pushover`, and `timeHistory` with `nonlinear` take the heat of shells and of members too,
also with `second_order`, hinges, and fibers: what cannot grow is compressed, loses stiffness, and may yield.
A section with `reinforced` needs `alpha_per_kelvin`, the same for its concrete and its bars. The strains of
fibers and of `reinforced` shells are those that make stress, without the one of the heat.

`cases[].area_loads` loads a floor, a roof, or a facade that has no shells:

```json
{"nodes": [1, 2, 3, 4], "force_per_area": [0, 0, -2000], "span": [1, 0, 0]}
```

`nodes` are the corners of a flat convex panel, in order. With `span`, strips along that
direction pass half of their load to each of the two edges they meet. Without it the panel is
a rectangle, and each point loads its nearest edge. An edge passes its load to the members
along it, or to the sides of the shells where there is no member; an edge with nothing is an
error. Diagrams, mass, and stories include it as any member load. Derivation:
[ENG-LOAD-005](../provenance/ENG-LOAD-005.md). Example:
[floor and tank](../crates/engine-api/fixtures/input/valid/area-loads.json).

`cases[].seismic_load` makes a case the equivalent lateral force of an earthquake. It needs
`model.stories`:

```json
{"name": "EX+", "loads": [], "seismic_load": {
  "direction": [1, 0, 0], "coefficient": 0.15, "exponent": 1.2, "eccentricity": 0.05,
  "weight": [{"case": "dead", "factor": 1}, {"case": "live", "factor": 0.25}]
}}
```

The base shear is `coefficient` by the weight of those cases above `base`, or `base_shear` in
N. Each story takes a part in proportion to its weight by its height to the `exponent`, and
passes it to its nodes by their weight. `eccentricity` adds a torsion: force by eccentricity
by the width of the story across the direction, positive about +Z. Write a case for each
direction and sign. The coefficient, the exponent, and the eccentricity come from a code: the
engine has none.

`"torsion_amplification": {"limit": 1.2, "maximum": 3}` increases that torsion in the stories
that already twist. The engine solves the case once with the original torsion and takes, at the
upper level of each story, the greatest displacement along the direction over the mean of the
greatest and the least. The torsion of the story is multiplied by that ratio over `limit`,
squared, from 1 to `maximum`, and `amplification` in `seismic_loads` has the factor. It needs a
structure without nonlinear springs.

The case has no other loads; combine it. `seismic_loads` at the root of the results has the
weight, force, and torsion of each story. In `linearStatic`, each story of the case has
`lateral`: its stiffness, the ratios to the story above and to the three above, and the
greatest drift over the mean one. Compare them with the limits of a code to find soft stories
and buildings that twist. Derivation: [ENG-LOAD-006](../provenance/ENG-LOAD-006.md). Example:
[building](../crates/engine-api/fixtures/input/valid/seismic-building.json).

### 7.2.2. Stories

The optional `model.stories` and `model.groups` collections ask for results by story:

```json
"stories": [{"id": "P1", "bottom": 0, "top": 4}],
"groups": [{"id": "wall", "shells": [101]}, {"id": "frames", "members": [11, 12, 13]}]
```

Heights are in m, Z in D3 and Y in D2, and each level needs nodes. A group names members,
springs, and shells to read together, and groups may share them. `stories` of each case and
combination has:

- `drift_x` and `drift_y`: the greatest and the least relative displacement over the height
  among the vertical lines, each with its upper node. They are elastic, without code factors;
- `bottom` and `top`: `[Fx, Fy, Fz, Mx, My, Mz]` that the part above applies on the part
  below, just above the lower level and just below the upper one, in global axes. Gravity is
  negative along the height and a lateral load keeps its sign. The loads of a level belong to
  the story below it;
- `groups`: the same forces for each group that reaches the story. With `along`, a horizontal
  direction, those of a group are along it, along `Z × along`, and along Z. A wall that does not
  follow X or Y needs it in a spectrum, which combines the modes in these axes.

`stories` at the root has what does not depend on the case: the points of the moments
(`bottom_point`, `top_point`), the mass and its center, and the center of rigidity, which is
the point that stays in place when a torque turns the diaphragm of the upper level. Move the
moments to one point before adding groups.

`linearStatic`, `pDelta`, `pDeltaCombinations`, `timeHistory`, `nonlinearStatic`, `pushover`, and the envelopes of
`responseSpectrum` give all of it. `modal` and `buckling.linear` only give the root.
Example: [building](../crates/engine-api/fixtures/input/valid/stories-building.json).
Derivation: [ENG-ANL-011](../provenance/ENG-ANL-011.md).

### 7.2.2.1. Second order inside a member

A frame member bends exactly under its own loads, but the axial force acting on its
deflection is only approximate between its nodes. `member_parts` in the options of `pDelta`,
`pDeltaCombinations`, and `buckling.linear` divides every frame member into 1, 2, 4, or 8
equal parts inside the engine. The nodes and members of the results do not change. Errors for
one column modeled as one member:

| Column | 1 part | 2 parts | 4 parts |
| --- | ---: | ---: | ---: |
| Buckling, pinned ends | 21.6 % | 0.75 % | 0.05 % |
| Buckling, fixed and pinned | 48.6 % | 2.6 % | 0.2 % |
| Buckling, fixed ends | not found | 1.3 % | 0.75 % |
| Moment with a load along it, at 0.3 of its Euler load | −7.9 % | −0.1 % | −0.01 % |

Without `member_parts` a document uses 1, so existing documents keep their results.
`Structure`, in Rust and Python, uses 2 in P-Delta and 4 in buckling. Dividing costs time: a
frame of 8 658 members takes 1.5 times as long with 2 parts and 3 times with 4.

With more than one part, each buckling mode has `members`, the shape between the nodes: a
column can buckle between two nodes that do not move. Each interior section has its three
displacements and its three turns. They are the rows that `matrices` has for the same
`member_parts`, and its `joints` says which, so K·φ = −λ·Kg·φ can be checked row by row. In a
member that warps, `twist_rate` is how fast it turns about its axis along it, and
`end_twist_rates` at its ends. They follow from the turns, so `matrices` has no row for them.
In a column between forks they are 0.5 % below the exact ones with 4 parts.
Symmetric structures have equal
factors; if the last mode requested is one of them, the rest of its group is not returned.
Derivation: [ENG-ELM-011](../provenance/ENG-ELM-011.md).

### 7.2.2.2. Strips

A strip of the optional `model.strips` reads members, springs, and shells as one bar in space: a
coupling beam or a wall made of shells, a band of a slab, or a beam together with its slab.

```json
"strips": [{"id": "coupling", "shells": [117, 118], "from": [2, 0, 2.5], "to": [4, 0, 2.5]}]
```

- `from` and `to` are the ends of its axis, m. The moments are about the axis, so put it where the
  section has its origin.
- `orientation` is the reference for local z, as in a member: Z without it, or X if the strip is
  vertical. Local y is `z × x`.
- `positions`, x/L in increasing order, are where to cut. Without them, there is a cut at both ends
  and at every line of nodes.

`strips` of each case, combination, and envelope has the stations of each strip with `forces_local`
`[N, Vy, Vz, T, My, Mz]`, with the signs of a member, and `concurrent` in a spectrum. A cut inside
the strip has two stations: before and after the loads and supports at its nodes.

The forces are in equilibrium with the loads for any mesh, unlike the stresses of the shells added
by hand. A plane between nodes also counts the loads along members and over shells beyond it. Those
along the side of a shell, or that change inside it, act at its nodes, and in `nonlinearStatic` all the
loads of an element do: there, cut at lines of nodes. Only the members and shells of the list count, so it
needs all those of its width.
Example: [strips](../crates/engine-api/fixtures/input/valid/strips.json).
Derivation: [ENG-ANL-014](../provenance/ENG-ANL-014.md).

### 7.2.2.2.1. Pairs of diagonals that work as one strut

An infill, or a brace without bolts, only pushes, and `linearStatic` does not know which of its two diagonals does.
Give each diagonal of the bay half of the area of the strut, and say that they are a pair:

```json
"struts": [{"id": "bay", "members": [7, 8]}]
```

- In each case and combination, the diagonal that the sway of the bay compresses takes the difference between the
  axial forces of both, and the other one has none. `struts` of its results has the `member` that works and
  its `force`, N.
- Displacements, forces, reactions, strips, stories, and envelopes are those of the frame with that strut, not a
  correction of some of them. A combination is solved with its own senses: it is not the sum of its cases.
- What both halves have in common, such as the shortening of the columns under the floors, does not load the strut.
- Both members are `truss3d.linear`, or `truss2d.linear`, with the same section and law, and cross a rectangular bay.
- Only `linearStatic` accepts it. In a spectrum the sense of each mode is arbitrary, so no corrected column force
  could be combined: leave the two halves. The shear of the bay and the force of the strut, the difference
  between both, are right as they are. In `nonlinearStatic`, use diagonals that only push.

Derivation: [ENG-MPO-003](../provenance/ENG-MPO-003.md).

### 7.2.2.3. Envelopes of cases and combinations

`load_envelopes`, beside any analysis that gives forces, looks for the greatest and the least value of
each response over the cases and combinations that you name:

```toml
[[load_envelopes]]
id = "strength"
of = ["U1", "U2", "U3", "U4"]
stations = 21                      # optional: the curve of each member, at 21 places
[options]
allow_experimental = true
```

`results.load_envelopes` has `nodes`, `members`, `shells`, `stories` with their groups and drifts,
`strips`, and `ground`. Each row of responses, such as `[N, Vy, Vz, T, My, Mz]`, has `maximum` and
`minimum`:

- `rows[i]` is the whole row when response `i` is extreme, so the extreme is `rows[i][i]` and the rest is
  what acts at the same time.
- `from[i]` is the case or combination that gives it. On a tie, the first name of `of` governs.
- `at[i]`, only in the `extremes` of a member or strip, is its x/L.

`extremes` of a member has its true peaks: it looks at every section where the diagrams of any of the
combinations turn. `stations` is the curve along the member. Without the field of the same name in the
input, it has the sections that all the cases share, often only the quarters of the span, and the line
between two of them can pass up to `w s²/8` inside the diagram, with `s` the distance between them. With
`stations = n`, from 2 to 1001, it has `n` places evenly spaced from end to end, each one with the greatest and
the least of all the combinations there. A force or moment at a point of the member makes its diagrams jump,
so each one adds two places, whichever case has it: its own, with the forces before it, and the next number,
with those after it. Draw straight lines between them all.

- In `linearStatic` the results of the cases do not grow. The other methods read their own `stations` at
  those places too, and search there the extremes in time.
- With a spectrum the greatest moment of a loaded member is not where that of its loads is. With the
  field, it is searched there and read again; without it, the sections are at most 1/16 of the member apart.
- Strips keep their own cuts.

From Rust, `Structure::load_envelope_curve`; from Python, `structure.load_envelope(id, of, stations=21)`.

With a spectrum, name its `combinations`: only the
axial force and both moments are known to act together, and the rest of the row is null. An envelope is
not a state in equilibrium: design with its rows, not with its extremes joined.

[Example](../crates/engine-api/fixtures/input/valid/load-envelopes.json). Derivation and limits:
[ENG-ANL-022](../provenance/ENG-ANL-022.md).

### 7.2.2.4. Supports that move in each case

`prescribed` in the model imposes displacements in every case, without factors. In a case it belongs to that
case, so each load, settlement, and shift of the ground is one case, and combinations multiply it by its
factor like a load:

```toml
[[cases]]
name = "sinks"
[[cases.prescribed]]
node = 4
dof = "Uz"
value = -0.012   # m, or rad for Rx, Ry, and Rz

[combinations.ground]
dead = 1.2
sinks = 1.0
```

- The DOF must be restrained in `supports`, because the other cases hold it still. All the cases then share
  one stiffness and one factorization.
- `linearStatic`, with its combinations, `pDeltaCombinations`, `nonlinearStatic`, where the load factor
  multiplies them too, and the `static_loads` of `responseSpectrum` take them. The other methods refuse them.
- An earthquake with settlements is a combination of `responseSpectrum` whose `static_loads` have the case.
  The `combinations` of the document go beside them, so one document holds every combination of a building,
  and `load_envelopes` and `concrete_design` take them all.
- `model.prescribed` must then have no values other than zero. From Rust, `Structure::case_settlement`; from
  Python, `structure.settlement(node, dof, value, case="sinks")`.

### 7.2.2.5. Rigid pieces between nodes, and floors that deform

`model.rigid_links` makes nodes follow a master as if a rigid piece joined them: a wall and the beam that
reaches its face, a column under the edge of a footing, or a machine on its base.

```toml
[[rigid_links]]
  master = 3
  slaves = [5, 7]
  dofs = ["Ux", "Uy", "Uz"]          # a pin; without it, every component of each slave
```

- The slave moves `u = u_m + θ_m × r`, with `r` from the master to it, for small rotations. Its forces, with
  the moment of their arm, go to the master without any added stiffness. The master needs the rotations
  that move its slaves: a truss node cannot be one, unless there is no arm.
- A component follows only one node. A master can follow another one, and a node of `diaphragms` can be a
  master, or a slave in the components that the floor leaves free, `Uz`, `Rx`, and `Ry`.
- A component that follows another cannot have a support or an imposed movement: put them on the master.
- They work in every method of frames and shells. `pDelta`, `pDeltaCombinations`, and
  `buckling.linear`, and `stagedConstruction` with `second_order` count how the force of the link turns
  with its arm; `nonlinearStatic`, `pushover`, and
  `timeHistory` do not, so keep short the vertical arms with much load there.
- In `stagedConstruction` a link acts from the stage in which some part reaches its slave, and while one
  does. The slave starts where the drawings have it, or with `position = "deformed"` where the rigid piece
  takes it, and from then on follows its master. A slave that no part ever reaches, as the end of an arm
  with a load, exists while its master does.
- `stories` count what a link carries across a level. The strips count only their members and shells.
- For the size of a joint at the end of one member, `offset_i` and `offset_j` need no more nodes.

From Rust and Python it is `Structure.rigid_link(master, slaves, dofs)`.

**A floor that deforms in its plane**, such as a deck, needs no block of its own: draw it with `shells`
between the nodes of the frames, with a `stiffness` section whose `membrane` has the shear stiffness
of the deck, N/m, instead of a diaphragm. If it does not bend, give it a small `bending`, and do not hold
`Rz` in its nodes, which would stiffen it. The forces of the
floor come in `shells`, and the floor may have openings or change from one bay to another. Two rigid
bodies joined by a flexible part take two diaphragms with shells between them.

### 7.2.3. Response spectrum

A symmetric plan has its modes in pairs of the same frequency. If `mode_count` ends inside a
pair, or a larger group, `modal`, `responseSpectrum`, and `timeHistory` add the rest of it and
warn with `API-W-MODES-ADDED`: one mode of a pair has only part of their mass. With a table
per mode, the added ones use the last table.

`responseSpectrum` solves each mode, recovers every displacement, force, and drift with its
sign, and only then combines them: between modes with `srss` or `cqc`, and between directions
with `directional_combination`:

- `srss`: square root of the sum of squares;
- `weightedSum`: the sum;
- `percentage`: each direction in full with `secondary_factor` of the others, such as 0.3, and
  the greatest of those sums. It includes a vertical direction like any other;
- `cqc3`: the greatest value when the first two spectra turn together about the third axis.
  The directions must be perpendicular. With the same table in both, `directional_factors`
  such as `[1, 0.85]` say how much weaker the second one is.

The tables, the factors, and the shares come from the user or from a code: the engine has none
built in. `directional_factors` multiply each spectrum in every rule.

A few modes leave mass out, above all in stiff or low stories. `residual_acceleration` in a
direction applies it to that mass as a static load, which adds with SRSS. It is usually the
acceleration of the spectrum at period zero. Compare `cumulative_mass_fraction` before
leaving it out. `residual` in the envelope of the direction has what it adds, with its sign.

`minimum_base_shear` in a direction, in N, is the least base shear that a code accepts, such as
a share of the static one. If the shear is smaller, the spectrum of that direction is
multiplied by their ratio, and `scale` in its envelope has it. Every value grows, drifts too:
if your code does not scale drifts, read them from a run without the minimum.

`eccentricity` in a direction, such as 0.05, adds an accidental torsion. It needs `model.stories`
in D3. The shear of each story along the direction is combined between modes, and what each
floor adds to it acts at that share of its width from its center of mass. The moments of all the
floors act together as a static load to either side, and their response adds to every value with
its sign. At the base the torsion is the base shear by the eccentricity.
`torsion_amplification` increases them as in `seismic_load`, with the worse of both sides.
`accidental_torsion` in the envelope has the force, the moment, and the factor of each story.
The modes do not move: a code that asks for them with the mass out of place needs other models.

`envelopes` has one entry per direction, without its factor, and last their combination. Each
one has `nodes`, `members`, `shells`, `stories`, `base_shear` along the direction, and
`base_force` along X, Y, and Z. Read them as `±`: they have no sign and do not act together.
Do not add or subtract them to get another response, because the result is not its greatest
value; that is why drifts and story forces are given. `extremes` goes from minus the greatest
value to it, and `drift_x.min` is the line that drifts least.

A column needs its axial force and both moments at once. `concurrent` in each station has
three rows of `[N, My, Mz]`: the values when N is greatest, when My is, and when Mz is. The signs
of a row can only change all together. The greatest three taken together are safe but heavier.
`concurrent` in each story and in each of its groups does the same for a wall, at both levels,
with the vertical force and the moments about X and Y (in the plane, `[Fy, Mx, Mz]`).

`combinations` in the options adds gravity, for design:

```json
"combinations": [{"id": "1.2D+0.5L+E", "spectrum_factor": 1.0,
  "static_loads": [{"case": "D", "factor": 1.2}, {"case": "L", "factor": 0.5}]}]
```

`seismic_combinations` in the results has one entry for each, with `maximum` and `minimum`: the
static response plus and minus `spectrum_factor` times the last envelope, that of all the
directions. Every value has its sign, but those of `maximum` do not act together. Design with
the rows of `concurrent`, which do: three with the greatest N, My, and Mz, and three with the
least. Here their signs are final. Six states bound each force, not every mix of them: with
`srss` or `cqc3`, the greatest value of another sum of the three follows from the envelope as
the root of `a·C·a`, where `C[i][j] = concurrent[i][j] · concurrent[i][i]`.

The static part is linear, without P-Delta. Loaded members are read at 17 sections and where
the static moment turns in any of the combinations. With rigid offsets, the first and last
sections are the faces of the joint. Imposed displacements of the model are rejected here:
those of a case, `cases[].prescribed`, act with its factor.

**Everything in one document.** The `combinations` of the document, without an earthquake, are solved
too, and `combinations` in the results has them as `linearStatic` does, with all the forces of a row acting
together. `load_envelopes` and `concrete_design` then take loads, earthquake, and supports that move by
their names:

```toml
[combinations.U1]
dead = 1.4
[combinations.U2]
dead = 1.2
sinks = 1.0                        # a case with `prescribed`

[[load_envelopes]]
id = "strength"
of = ["U1", "U2", "1.2D+0.5L+E"]   # the last one is of the options of the spectrum
stations = 21
```

A name cannot be in both lists. From Rust, `SpectrumOptions::with_loads`; from Python,
`response_spectrum(..., with_loads=True)`: without it they leave out the combinations of the structure.
Example: [one document](../crates/engine-api/fixtures/input/valid/one-document.json).

Examples: [building](../crates/engine-api/fixtures/input/valid/spectrum-building.json) and
[with gravity](../crates/engine-api/fixtures/input/valid/spectrum-gravity.json).
Derivation: [ENG-ANL-012](../provenance/ENG-ANL-012.md).

**Spectrum of a record.** `recordSpectrum` needs no structure: it gives the spectrum of records of
accelerations, to compare them with that of a code before a `timeHistory`, or to use it as `pairs`:

```toml
[analysis]
  method = "recordSpectrum"
  damping = [0.02, 0.05]
  periods = [0.0, 0.1, 0.2, 0.5, 1.0, 2.0]
  [[analysis.records]]
    id = "north"
    time_step = 0.01
    accelerations = [0.0, 0.12, -0.31, 0.05]      # m/s²
```

`record_spectra` has one entry for each record and damping ratio, with the greatest relative
`displacement` and `velocity`, absolute `acceleration`, and `pseudo_acceleration` of each period. The record
is straight between its points, the peaks are also found between them and after its end, and a
period of 0 is a rigid body. `responseSpectrum` takes the pseudo-acceleration. Zeros at the end of the
record are not needed. In Python it is `mamut_engine.record_spectrum.run`.

### 7.3. Full Newton with load control

```json
{"method": "nonlinearStatic", "options": {
  "case": "P", "load_factors": [0.25, 0.5, 1.0],
  "tolerance": 1e-10, "force_scale": 16, "max_iterations": 30
}}
```

`load_factors` contains **absolute** factors rather than cumulative increments.
Zero, negative values, repetitions and unloading are allowed. From one to 16384 steps and
maximum corrections per step. `tolerance` controls `‖R_libre‖∞/force_scale`.
Positive SI scales are the user's responsibility, especially when
forces and moments coexist. Optionally,
`displacement_tolerance` with `displacement_scale`, and `energy_tolerance` with
`energy_scale` may be added. Each additional criterion requires its scale; all active
criteria must be satisfied. Scales of inactive criteria serialize as 1 if omitted.

A single `NewtonSystem` with its committed history is retained throughout all
steps. Variable springs are excluded from the linear matrix to avoid counting
their stiffness twice. Prescribed displacements are constant, without a load
factor. This method does not support combinations (`ENG-E-0013`). Shells are elastic unless their
section is `reinforced`. Corrections are shortened when they overshoot, only with fiber members, plastic
hinges, `reinforced` shells, or ground without tension. There is no
automatic subdivision or retry.

`convergence.steps[]` retains the factor, iterations, absolute and relative
norms, `converged`, and for each accepted step `results` with nodes/members
and `element_states` in the order of nonlinear springs in the input. Reactions
include variable spring forces. Member extrema
are sampled at the domain's five stations; exact interior extrema are not promised
in this analysis. `cases[0]` contains the last step
if the entire run completes.

On nonconvergence, `results` and `element_states` of the failed attempt are null:
`status: "notConverged"`, diagnostic `ENG-E-0007`, exit 4 and no subsequent
steps. If the tangent is singular, `unstable`/`ENG-E-0006`
and `convergence.failed_factor` are returned. Accepted results are retained within
`convergence`, alongside `accepted_factor`; top-level `cases`, `nodes` and `members`
are emptied according to the existing error policy. Cancellation between steps
(`newtonStep`) also removes convergence. `API-E-SFC-OPTIONS` explains incompatible
or out-of-range options; it is available through `explain`.

### 7.3.1. Fiber members and pushover

A member with `"element": "frame2d.fiber"` and `"law": ""` takes its laws from the
`fibers` of its section:

```json
{"id": "column", "properties": [], "fibers": {
  "patches": [{"law": "concrete", "y": [-0.2, 0.2], "z": [-0.2, 0.2], "strips": 20}],
  "bars": [{"law": "steel", "area": 1.2e-3, "y": -0.15},
           {"law": "steel", "area": 1.2e-3, "y": 0.15}]}}
```

Local y is measured from the member axis. The bars add to the patches: the concrete they
displace is not removed. These members run in `nonlinearStatic`, `pushover`, and
`timeHistory` with `nonlinear` ([below](#7612-vibration-wind-moving-loads-and-steps)), and each result has `sections`: strain at the axis, curvature, axial force,
moment, and the least and greatest strain of each law at seven points. One member per
beam or column is enough: the strength does not depend on the mesh. With `second_order` it
includes the moment of the axial force on its own deflection, so it needs no `member_parts`.

Where concrete crushes, the strain gathers in a short length. `crushing_length`, optional in
`fibers`, is the length of member, m, that crushes with the strains of the law; by default,
the depth of the section. It changes the curve past its peak more than the peak itself.

In space the element is `frame3d.fiber`, with an `orientation`. It bends about both axes at
once, with their interaction and that of the axial force, and `second_order` acts in both
planes. Torsion is elastic and apart: `torsion` is GJ, N·m². `patches` need `strips_z`, bars
take `z`, and a section of any shape can also have:

```json
"polygons": [{"law": "concrete", "strips": 12, "strips_z": 12,
  "points": [[-0.2, -0.2], [0.4, -0.2], [0.4, 0.05], [0.05, 0.05], [0.05, 0.4], [-0.2, 0.4]]}],
"circles": [{"law": "steel", "center": [0, 0], "radius": 0.1, "inner_radius": 0.09,
  "rings": 2, "sectors": 36}]
```

Polygons may be concave and have `holes`. Each fiber has the exact area and centroid of its
part, so N is exact in the elastic range with any division. The plane takes these shapes too. The
results add `curvature_y` and `moment_y`, about local y. Without `crushing_length`, the zone is
the lesser depth of the section. Measurements are in [ENG-ELM-016](../provenance/ENG-ELM-016.md).
Example: [column with an L section](../crates/engine-api/fixtures/input/valid/pushover-space.json).

A spatial member, elastic or of fibers, can instead gather its damage in plastic hinges at its
ends. `hinge_i` and `hinge_j` of the member name one of `model.hinges`:

```json
{"id": "column", "exponent": 2, "repeated": 0.2,
 "capacity": [{"axial": -3e6, "about_y": [1e4, 1e4], "about_z": [5e3, 5e3]},
              {"axial": 0, "about_y": [3.8e5, 3.8e5], "about_z": [1.8e5, 1.8e5]}],
 "curve_y": [[0, 1], [0.02, 1.1], [0.05, 0.6]], "curve_z": [[0, 1], [0.02, 1.1], [0.05, 0.6]]}
```

`capacity` has, for each axial force, the magnitudes of the negative and the positive moment
about local y and z. Both moments together stay inside
`(|My|/cy)^exponent + (|Mz|/cz)^exponent = ratio^exponent`, and `curve_y` and `curve_z` give that
ratio against the plastic rotation, in rad: hardening, softening, and what is left. The engine
carries no values: take them from tests or from the code you use. `repeated`, from 0 to 1, is the
part of the rotation of repeated cycles that also spends the curve. The hinge has no flexibility
of its own before it yields. Results have `hinges` in each member, with their plastic rotation,
moments, and `usage`, 1 while the hinge turns. The axial force moves the surface but causes no
plastic elongation. In space, `second_order` also takes elastic members, and walls and slabs
([below](#7615-walls-and-slabs-up-to-damage)). Measurements are in
[ENG-ELM-017](../provenance/ENG-ELM-017.md). Example:
[portal with hinges](../crates/engine-api/fixtures/input/valid/pushover-hinges.json).

```json
{"method": "pushover", "options": {
  "gravity": [{"case": "G", "factor": 1}], "lateral": "H",
  "control": {"node": 5, "dof": "Ux"}, "targets": [0.12], "step": 0.004,
  "second_order": true, "tolerance": 1e-8, "max_iterations": 25
}}
```

Gravity stays constant while the control displacement goes through `targets`, so the curve
continues past the greatest resistance. The lateral case may be a `seismic_load`, and with
`model.stories` each state has its drifts and story forces. `pushover.steps` has the curve, and `cases` has
the states `gravity`, `peak`, and `final`. It is `Experimental`.

A building in space moves as a whole with `model.diaphragms`, and twists if its strength or its
mass is not centered. The lateral pattern is one of:

- `lateral`: a case.
- `lateral_cases`: cases with factors, such as `[{"case": "X", "factor": 1}, {"case": "Y", "factor": 0.3}]`.
- `lateral_pattern`: in proportion to the mass, with `mass_kind` and, optionally, `mass_source`.
  `{"kind": "uniform", "direction": [1, 0, 0]}` is the mass times the direction, and
  `{"kind": "modal", "direction": [1, 0, 0], "mode_count": 3}` the mass times the mode with the most
  mass along it, or times `mode`. Its resultant along the direction is 1 N for a factor of 1.

  With `model.stories`, `eccentricity` moves the force of each floor sideways by that share of its width
  across the direction, from -1 to 1: a moment about +Z when it is positive, shared by the masses.

`control` is a node with its `dof`, or with `angle`, rad, from global X towards Y: the displacement and
the base shear of the curve are then along that angle, which may differ from that of the pattern.

A plastic hinge inside a bar needs no field: divide the bar there with a node, and give `hinge_j` to
the first part or `hinge_i` to the second, not both. The node adds nothing to an elastic bar.

The falling branch of concrete is stretched so that it crushes over `crushing_length`, so a strain of
`sections[].strains` past the peak is not one of the law as it was written. `law_strains: true` in the `fibers` of the
section adds `law_min` and `law_max`, which are, to compare them with `ecu`.

`states` lists displacements of the control whose results are wanted, as cases `state1`, `state2`…

`performance` looks for the displacement that an earthquake asks:

```json
"performance": {"direction": [1, 0, 0], "spectrum": {…},
  "rule": {"kind": "n2", "corner_period": 0.5},
  "fit": {"kind": "hardening", "secant": 0.6}, "iterate": true}
```

The structure becomes one mass that moves with the shape of the pattern, its forces over the
masses. The curve becomes two lines with the same energy: `plastic`, horizontal after yielding, or
`hardening`, which ends on the curve and crosses it at `secant` times the yield force. `rule`
gives the displacement: `n2`, the N2 method of Fajfar, or `coefficients`, a table of the
caller by period and by the ratio of the elastic force over the yield one. With `iterate` the
lines are fitted up to the displacement found. `pushover.performance` has the point, and the
case `performance` the structure there. This serves buildings that move mostly with one mode; it
does not see the duration of the earthquake.

With `"combination": "srss"`, or `"cqc"` and `damping`, in a modal pattern, every mode with mass
along the direction pushes up to its own performance point, and `envelopes` has the combination of
what each one adds to gravity: the modal pushover (MPA). While nothing yields it is the response
spectrum. Use its displacements and drifts; a combined force can pass what a member that has
yielded resists. The cases `mode1`, `mode2`… have the state of each one.

Measurements are in [ENG-ANL-016](../provenance/ENG-ANL-016.md). Example:
[building with a wall](../crates/engine-api/fixtures/input/valid/pushover-building.json).

If a column crushes at once, the curve drops to the closest equilibrium farther ahead. If
there is none, as when the columns cannot carry gravity, it ends there with `stopped` and
`API-W-PUSHOVER-STOPPED`. After a base crushes there can be several equilibria, so compare
two steps before using that part of the curve. Measurements are in [ENG-ANL-010](../provenance/ENG-ANL-010.md).

Example: [concrete column](../crates/engine-api/fixtures/input/valid/pushover-column.json).

### 7.4. Reinforced concrete sections

`concreteSections` compares given forces with what each section resists. It needs an empty
structural model, cases, and combinations, and `options.allow_experimental = true`. The engine
knows no code: material curves, strain limits, reduction factors, strut angle, and crack spacing
come from the input.

`concretes` and `steels` are materials with an `id`. `curve` gives the strength and
`service_modulus` the cracked state; each one is required only by the check that uses it. A
section has an outline (`rectangle`, `circle`, or `polygon`, with `holes`), `regions` with
another concrete, and `bars`. `centered: true` puts the origin at the centroid of the outline,
where the analysis has the member axis. Forces are `[axial, My, Mz]`, with tension positive, on
the axes of `concurrent` in the results of an analysis. A section asks for one or more of:

- `strength`: `demands` give `utilization`, up to 1 when it resists, and the point of the
  strength surface that they reach. `diagrams` give interaction curves.
- `service`: strains, stresses in each concrete and bar, and secant stiffness, without tension
  in the concrete. `cracks` adds the crack width.
- `webs`: strength to shear and torsion with stirrups, and the share of the stirrups and struts
  that each demand uses. `strut_cot_range` instead of `strut_cot` takes the angle that resists
  most between two limits, and the result says which one it is.
- `shear`: the webs along local y and z together. `exponent` joins the shares `a` and `b` of both
  directions as `(aⁿ + bⁿ)^(1/n)`: 1 adds them and 2 is an ellipse.

In `service`, `bond` instead of `cracks` calculates the crack spacing and the strain that the
concrete between cracks takes away, from the bars in the strip in tension. Its factors come from
the code too. `curvature` adds the mean strains between those of the section without cracks and
those of a crack, with the shrinkage of the concrete; deflections use them.

The curve `mander` is the concrete confined by its `hoops` (Mander, Priestley, and Park, 1988), and
without `hoops` a cover that spalls. The hoops can be round, a spiral, or rectangular with ties and
a different pressure in each direction.

`plain` in `shear` is the shear and torsion that the section resists without stirrups, where it has
no web or tube.

**Bars that end near the section.** `anchorage` of a group is `{"available": 0.3, "needed": 0.6}`: the
length that its bars have beyond the section, and the one that their whole force needs, m, which you
calculate with your code. The force of a bar grows in a straight line from its end, so here the group
works with half its area, and with all of it from `needed` on. It is the same rule as `bars` of a
member (7.5), for one place, in every check of the section: `strength`, `service`, and `hinge`. The
stresses of `service` are those of the part that works. A group with `available` 0 does not work, nor
is it in the bars of `service`. With `options`, each one has its own `anchorage`; the engine
still compares them by their whole area. It does not go with `stress`, with `construction`, or in a
section of `members`.

**Options.** A group of bars can have `options`, each with its `area` and `layout`, instead of one
`area` and `layout`. A web that `shear` names can have `stirrup_options` instead of `stirrups`. The engine takes the
stirrups with least steel that resist, and then the bars with least steel that resist every demand.
`chosen` says which ones; `enough: false` means that no option resists. `widest_crack` in `service`
also limits the options of the bars. Put in the options only bars that fit and that your code
allows: the engine does not check minimum steel, spacing between bars, or anchorage.

```toml
[[analysis.sections]]
  id = "column"
  concrete = "cover"
  shape = { kind = "rectangle", width = 0.4, height = 0.6 }

[[analysis.sections.bars]]
  steel = "mild"
  area = 500e-6
  layout = { kind = "rectangle", width = 0.4, height = 0.6, cover = 0.06, along_width = 3, along_height = 4 }

[analysis.sections.strength]
  crushing = 0.0035

[[analysis.sections.strength.demands]]
  id = "earthquake"
  force = [-1.2e6, 110e3, -320e3]
```

If a section cannot resist in the direction of a demand at any scale, as with a single bar and
bending toward it, the run ends with `ENG-E-0007` and names the section and the demand. The
derivation, accuracy, and limits are in [ENG-SEC-004](../provenance/ENG-SEC-004.md).
[Full example](../crates/engine-api/fixtures/input/valid/concrete-sections.json).

**Balanced state.** `balanced` gives the state where the concrete reaches `crushing` and the farthest
steel yields at once, for any shape and curves:

```toml
[[analysis.sections.strength.balanced]]
  angle = 0.0        # compressed face, as in `diagrams`
  axial = -200e3     # to balance, with the reductions of the strength; 0 without it
```

- `strength.balanced[]` has the `neutral_axis`, from the most compressed concrete, and the `point` of the
  strength there, with the bars of the section.
- `steel` counts the bars with bond that are in tension in that state, in all their layers, as one group.
  `ratio` is their area over that of the concrete from its most compressed point to their centroid: over
  `b·d` in a rectangle.
- `balanced_ratio` is the one that balances the concrete, the bars in compression, and `axial`. If `ratio`
  is above it, the concrete crushes before the farthest bar yields. It is `null` if the compression is so
  large that no steel balances it.
- `concrete_ratio` balances the concrete alone. With one layer it is the usual formula,
  `α·β·f/fy · εc/(εc + fy/E)`, whatever bars in compression the section has. Your code says which of the two
  it limits, and to what part of it.
- The farthest steel yields where its curve leaves its first straight line; give `yield_strain` for steel
  without a yield point. A tendon counts the strain that it has before. With profiles there is no `steel`.
- As `diagrams`, a section with options needs demands to ask for it: without them each member chooses its
  own bars, and the input is rejected.

In Python, `sections.SectionStrength.balanced(angle, axial)`; in Rust,
`engine_design::section::SectionStrength::balanced`. Derivation:
[ENG-SEC-016](../provenance/ENG-SEC-016.md).

### 7.4.1. Struts and ties

A low wall, a short coupling beam, or a deep beam does not keep its sections plane, so 7.4 does not
apply. `engine_design::struts` in Rust and `mamut_engine.struts` in Python model it as a plane truss
of concrete struts and steel ties.

```python
from mamut_engine import struts

wall = struts.Truss(
    nodes={"a": (0, 0), "b": (4, 0), "c": (0, 3)},
    bars={"edge": struts.tie("a", "c", 300e3), "strut": struts.strut("b", "c", 2e6)},
    supports={"a": (True, True), "b": (True, True)},
)
wall.strength({"c": (100e3, 0)}).factor  # 4.0
```

You give the truss and the strength of each bar, N, with the reductions of your code. With
`concrete`, the struts take their strength from their width, the faces of the nodes are checked, and
struts that cross share their concrete. `struts.grid` draws the truss of a rectangular part.
`concreteSections` does the same from JSON and TOML with `trusses`, which have the fields of 7.5 and
`demands` instead of strips; it then needs no `concretes` or `sections`. To take the loads from the
analysis, see `trusses` in 7.5. The result is the largest factor of the load for which some
set of forces is in equilibrium and exceeds no bar. `fixed` loads, such as gravity, do not grow with
the factor. For an earthquake, check both senses. Derivation and limits: [ENG-SEC-009](../provenance/ENG-SEC-009.md).

### 7.4.2. Bars of a slab

A shell gives `Mx`, `My`, and the torsion `Mxy`, and the bars of a slab only bend along themselves.
`engine_design::slab` in Rust and `mamut_engine.slabs` in Python give the moment that the bars of each
face need, per meter, with the least steel (Wood and Armer), for two directions at any angle:

```python
from mamut_engine import slabs

slabs.Mesh().required(mx=10e3, my=-8e3, mxy=3e3)
# FaceMoments(positive=(11125.0, 0.0), negative=(0.0, 8900.0))
```

Angles go from local x of the shell toward y, and `positive` is the face of its +z normal.
`utilization` compares given bars. In-plane forces and shear are not included, and the moment of the
bars comes from a section 1 m wide. To take the moments from the analysis, see `slabs` in 7.5.
Derivation and limits:
[ENG-SEC-010](../provenance/ENG-SEC-010.md).

### 7.5. Concrete design of the members of a structure

`concrete_design`, beside `analyses`, compares those sections with the forces of the analysis. It
is experimental. It has the `concretes`, `steels`, and `sections` of 7.4 and a list of `members`, of
`walls`, `trusses`, `slabs`, `footings`, `straps`, or several of them:

```toml
[[concrete_design.members]]
  members = [1, 2]
  section = "column"
  strength = ["dead", "lateral"]
  service = ["dead"]
  range = [0, 0.25]
  shear_tension = true
```

`strength` and `service` name cases and combinations of the results. `range` limits the part of
the length, x/L, for beams whose bars or stirrups change; without it every station counts.
`concrete_members` has, for each member, the station where each value is largest: `strength`,
`stirrups`, `struts`, `plain`, `concrete_stress`, `steel_stress`, and `crack_width`.

- `tendons` counts those of `stagedConstruction` as steel of the section; see "Prestressed and composite
  sections".
- `strips`, instead of `members` or beside it, compares strips of `model.strips` in the same way.
  `concrete_strips` has their results. For the slenderness of a strip, its cuts cover both ends and some
  place between 0.25 and 0.75 of its length.
- Up to 1 it resists. The engine does not say whether a member is acceptable.
- If the section has options, every member of the entry gets the same ones: those that all of them
  need. Use one entry per group of members that you will build alike.
- `unresisted` has the largest shear and torsion that nothing in the section resists. They are not
  checked, and `API-W-UNCHECKED-SHEAR` warns. Add the web, or `plain`.
- `shear_tension` adds the longitudinal tension of shear and torsion to the axial force. Without
  it, `longitudinal` gives the value and bending does not count it.
- With a response spectrum, name entries of its `combinations`. Bending uses the forces that act
  together (`concurrent`). Shear and torsion use their separate maxima, which is on the safe side,
  and `shear_tension` takes the larger shear of `maximum` and `minimum`.
- In `timeHistory` and `harmonic`, use `peak1`, `peak2`…: `maximum` and `minimum` do not act together.
  In `movingLoads`, use the cases of the controls.
- `modal` and `buckling.linear` give no forces and reject it.
- Outline points are `[y, z]` on the local axes, so a `rectangle` has its `height` along y. In
  space, local z of a horizontal member points up unless `orientation` changes it: the depth of
  such a beam is the `width` of the outline. If the member is stiffer about one axis and the
  outline about the other, the engine rejects them.

**Every place of a member.** `stations` gives what each place asks for and what it resists, for the
diagrams of a beam and to decide where its bars end. `bars` says which groups of the section do not
go along the whole member:

```toml
[[concrete_design.members]]
  members = [3]
  section = "beam"
  strength = ["dead", "lateral"]
  shear_resisted = true
  [concrete_design.members.stations]
    count = 21
    required_steel = true
  [[concrete_design.members.bars]]
    group = 1
    range = [0.2, 0.8]
    anchorage = [0.7, 0.7]
```

- `group` is the position in `bars` of the section, from 0, and `range` the stretch, x/L, where it is.
  `anchorage` is the length, m, over which its force grows from zero at each end; you calculate it with
  your code. With 0, the bar is held there by a hook or goes on beyond the member. `strength`, `service`,
  and the hinges of `capacity_shears` count the bars that work in each place.
- `concrete_members[].stations` has, in each case and place, the `force` with its `utilization`, the
  `moments` that the section resists about y and z in both senses with that axial force, and the shear
  with the one that is `resisted`. Where bars start or end there are two, `beside` that place.
- `count`, from 2 to 1001, adds as many places evenly spaced from end to end, 0 and 1 included, to those that
  the results already have: the quarters of the member and where its diagrams turn. The analysis reads
  its forces there, exact also with loads that change along the member and with a spectrum, so
  the members of the entry have those `stations` in the results of the cases too. `strength`, `service`
  and the cracks are compared at all of them, within `range`. Strips have the cuts of their shells and do
  not take it.
- `constant_axial` compares the moment with the axial force fixed. `utilization` makes the three forces
  grow together; both pass 1 at the same time, but their values differ. `constant_axial = true` in the
  `strength` of a section of `concreteSections` gives it for each demand.
- `required_steel` gives the least area of each group with which the section resists, the others as
  they are: `null` if none is enough. `bar_stress` gives the stress of the bars under the factored forces,
  with the curves of `strength`, which cannot be a `block`.
- `shear_resisted`, without `stations`, adds `resisted` to `stirrups`, `struts`, and `plain`.
- With a spectrum, a place where bars change takes the forces of the stations on both sides, which is
  on the safe side. `bars` does not go with options or `construction`.

**Slender columns.** `slenderness` in an entry of `members` adds to the moments of `strength` those
that compression causes when the member bends between its ends. It needs the bending `stiffness` of
the cracked member about local y and z. `length_factors` and an initial `bow` are optional. It
solves the bent shape with the moment diagram of each case. With a spectrum, whose maxima do not
act together, it takes the largest moment along the whole member, which is on the safe side.

```toml
[concrete_design.members.slenderness]
  stiffness = [2.7e7, 4.2e7]
  bow = [0.01, 0.01]
```

It does not include the sway of the storey. For that use `pDelta` or `pDeltaCombinations` with
`member_parts`, or `stagedConstruction` with `second_order`, which already bend the member, so
`slenderness` is rejected there. A compression
beyond the buckling load ends the run with `ENG-E-0007` and the name of the member.

**Deflections.** `deflections` lists beams, each made of one or more `members` in a row:

```toml
[[concrete_design.deflections]]
  id = "girder"
  members = [3, 4]
  service = ["quasi_permanent"]
  reference = "chord"
```

`concrete_deflections` has the largest deflection of each beam in each case, along local y and z.
It integrates the mean curvature of the sections that `members` give to each stretch, which need
`service.curvature`. `reference` is the line between both ends, or the tangent at the `start` or at
the `end` of a cantilever. For a long load, give the concrete a `service_modulus` reduced by creep.
`shear_stiffness`, `G·As` along local y and z, N, adds the deformation by shear, with one value for the
whole beam; without it, there is none. The deflection does not remember cracks from a larger load before.

**Capacity design.** A frame survives an earthquake if its beams yield in bending before anything
breaks in shear. The forces of the analysis do not say it, because the hinges set them. Give the
sections a `hinge` with their strain limits, and the steel a `hinge_curve` with its likely
strength; without it the hinge takes `curve`. `factor` in `hinge` multiplies the moment, for codes
that amplify it instead.

```toml
[[concrete_design.capacity_shears]]
  id = "girder"
  members = [3, 4]
  axis = "y"
  strength = ["seismic"]

[[concrete_design.joints]]
  node = 12
  strength = ["seismic"]

[[concrete_design.joints.directions]]
  toward = [1.0, 0.0, 0.0]
  shear_strength = 9e5
```

- `capacity_shears` puts a hinge at each end of a row of members and sways it both ways.
  `concrete_capacity_shears` has the place that uses most of the shear strength: the hinge moments
  over their distance, plus the shear of the loads along the row as if simply supported. `axis` is
  the local axis of bending. The moments of the analysis at the ends do not count, so a combination
  with or without the earthquake gives the same, except for the axial force.
- `joints` adds the bending strengths of the columns and of the beams around a node, without the
  reduction factors, and gives their least `ratio`. Your code says how large it must be.
- With `shear_strength`, a joint also has its horizontal shear: the chords of the beams that yield
  less the shear of the columns, bent to zero moment at the middle of each one.
- Use one member per storey for the columns of a joint: its height is that of the member.
- `torsion = true` in `capacity_shears` adds the torsion of the analysis at each place to the shear, with
  stirrups, struts, and the strength without them. Its sections need to resist it. Without `torsion`, and in
  `joints`, it is not compared. A `capacity_shears` entry rejects a response spectrum; use the
  combinations of `linearStatic`. `joints` accepts it, with the worst axial force of each member.
- Options of a section are chosen with the forces of `strength` in `members`, not with these.

**Infills that push the frame.** The diagonal of an infill goes from node to node in the model and bends nothing,
but the masonry leans on the column and on the beam beside the node. `infill_pushes` adds to them the shear and the
moment of that push:

```toml
[[concrete_design.infill_pushes]]
  id = "bay"
  infill = "panel"            # one of masonry_design.infills
  members = [4, 5]            # the diagonals: one that only pushes, or both halves

  [[concrete_design.infill_pushes.frame]]
    members = [1]             # a column, from corner to corner of the bay
    clear = [0.0, 3.25]       # its faces, m from its first node

  [[concrete_design.infill_pushes.frame]]
    members = [3]             # the beam above
    clear = [0.2, 5.8]
```

- `frame` has the columns and beams to push, up to four, each one with its members in a row. The engine finds on which
  side of the bay each one is, and so which end each diagonal reaches and toward where it pushes. Without `clear`, the
  clear part is all that bends, as when the members have `offset_i` and `offset_j` up to the faces.
- The strut leans on the length that [7.6.8](#768-masonry-walls-and-buildings) calls `seats`, and each member takes it
  with both ends held. The horizontal part goes to the columns and the vertical one to the beams.
- Every check of those members has it, in `strength` and in `service`, and so do `capacity_shears`. Where a place has a
  push, `infills` says how much of its `shear`, `[Vy, Vz]`, and `moment`, `[My, Mz]`, comes from each infill.
- In a case whose forces act together, the strut leans to the side of its sense. With a spectrum it can lean to either
  one, with the greatest difference between the axial forces of both halves, and come with any extreme of the
  analysis: safe, and a little over a single sense.
- With `overstrength`, in `strength` and in `capacity_shears`, it pushes to both sides with its strength without
  factors times this, whatever the analysis gives.
- `masonry_design` can have only `masonries` and `infills` then.
- The push does not change the analysis. What the far end of each member takes, a small part, acts on the other node
  of the model; to have it all in the analysis, divide the column where the strut leans.

[Example](../crates/engine-api/fixtures/input/valid/masonry-infill-push.json). Derivation and limits:
[ENG-MPO-003](../provenance/ENG-MPO-003.md).

**Walls.** A wall is a group of `model.groups`, made of shells, members, or both, that crosses the
levels of `model.stories`. An entry of `walls` gives it a section with its whole outline, flanges
included, and compares it at both levels of each story:

```toml
[[concrete_design.walls]]
  group = "core"
  section = "core"
  along = [1.0, 0.0, 0.0]
  strength = ["1.2D+0.5L+E", "0.9D+E"]
  shear_factor = 1.5
  sway = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]
```

- `along` is the horizontal direction of local y of the section: the length of a `rectangle` is its
  `height`. Local z is `Z × along`, so with `along = [1, 0, 0]` the outline is drawn as in the plan.
- A section with `centered` has its centroid where the group has it. Otherwise give `origin`, the
  `[x, y]` in the plan of the origin of the outline. With `[0, 0]` you can draw the wall with the
  coordinates of the building.
- `stories` limits the entry to some of them, for walls whose thickness or bars change.
- `shear_factor` multiplies the shear of `strength`, for codes that ask more shear than bending.
- `slenderness` bends the wall out of its plane between floors that hold it, as in a column. It
  needs `linearStatic`, `timeHistory`, `harmonic`, `movingLoads`, or `responseSpectrum`. A spectrum does not give the diagram
  between floors, so all the states of both levels count there, which is on the safe side.
- For an opening, make one group per pier. The beam that joins the piers goes in `members`: as a
  member, or as a strip if it is made of shells.

`concrete_walls` has one entry per wall and story, with the values of `concrete_members`; `position`
is 0 at the lower level and 1 at the upper one. Two more values help to decide on boundary elements:

- `gross_compression` is the largest compression of the outline if it stayed elastic.
- `sway` has, toward each direction and back, the deepest compressed zone with the axial force of
  every case and no reduction factors. `depth` and `length` go along that direction. The floors
  keep the wall from bending the other way, so a flange counts whole.

`trusses` carries the loads of strips of `model.strips` with struts and ties, for low walls, short
coupling beams, and deep beams. Used alone, it needs no `concretes` or `sections`:

```toml
[[concrete_design.trusses]]
  id = "low"
  strips = ["wall"]        # its axis goes from the held end to the loads
  across = "z"             # local axis of the strip for the second coordinate
  supports = ["a", "b"]
  strength = ["0.9D+E"]
  nodes = [{ id = "a", at = [0, -1.8] }, { id = "b", at = [0, 1.8] }, { id = "c", at = [3, -1.8] }, { id = "d", at = [3, 1.8] }]
  bars = [
    { id = "left", nodes = ["a", "c"], compression = 1.5e6, tension = 4e5 },
    { id = "right", nodes = ["b", "d"], compression = 1.5e6, tension = 4e5 },
    { id = "top", nodes = ["c", "d"], compression = 1.5e6, tension = 4e5 },
    { id = "strut1", nodes = ["b", "c"], compression = 1.1e6 },
    { id = "strut2", nodes = ["a", "d"], compression = 1.1e6 },
  ]
  loads = [{ nodes = ["c", "d"] }]
```

- `at` is `[along the strip, across it]`, m from its start and its axis.
- Each load of the strip goes to the nearest entry of `loads`, with its moment, so the truss has the
  forces of the strip at its start. Use one entry per floor or per loaded point.
- `nodes` of an entry share the axial force and the moment, and `shear`, or `nodes` without it, the
  shear. A moment needs two nodes apart.
- An earthquake acts in both senses: draw both struts and ask for both combinations.
- With a spectrum, a truss has one entry in `loads`: use one strip and one truss per story. It joins
  the extremes of axial force, shear, and moment in every way, which is on the safe side.

The engine can also draw the truss, size the struts, and choose the steel:

```toml
[[concrete_design.trusses]]
  id = "low"
  strips = ["wall"]
  across = "z"
  strength = ["0.9D+E"]
  section = "face"         # resists what the truss does not
  grid = { planes = [1.5, 3], steel_ratio = 0.02, edge = "edge", floor = "floor", web = "floor" }
  concrete = { thickness = 0.2, faces = [-2, 2], strut_stress = 12e6, node_stress = 14e6 }
  ties = [{ id = "edge", stress = 350e6, areas = [6e-4, 9e-4, 12e-4] }, { id = "floor", stress = 350e6, areas = [8e-4] }]
```

- `grid` puts columns of nodes from face to face at the start and at every plane, with struts both
  ways in each panel. Without `planes` it takes the end of the strip, and without `columns`, those
  that bring the struts of the first panel closest to 45°. `size` is that of every node, along and
  across the strip.
- `steel_ratio`, instead of `size`, lets the engine choose the nodes, every 5 cm: with the least
  steel that resists, the least sides. The columns at the faces share one side across the strip and
  those between them another; the start and each plane have their own side along it. It is the
  largest area of a tie over that of the concrete around it, the side of the node by the thickness:
  with 0.02, a tie of 800 mm² in a wall of 0.2 m needs a side of 0.2 m. `size` in each entry of
  `nodes` has the result.
- `concrete` gives the strength of the struts from their width and limits the push on each face of
  a node. In a truss of your own, give each node its `size`, and `strut = true` to the struts.
- `ties` have one or several `areas`, m². The engine takes those with least steel that resist every
  case. `enough: false` in `chosen` means that none does. A bar names its tie in `tie`.
- `section` is the whole section of the wall or beam, with all its bars. It resists the torsion and
  the forces out of the plane, and adds a record to `concrete_strips` with the name of the truss.
  The truss and the section can count on the same bars, because their uses add up: if the section
  uses 0.3, the truss has 0.7 left. `utilization` is the sum, and `outside.utilization` the part of
  the section. Its bars and stirrups can have `options`: the engine takes the stirrups with least
  steel that can work, and then the bars and `ties` with least steel together. The sum counts the
  bars of `section` over the length of the strip, and those that are in both, twice.
- `slenderness = { stiffness = 4e7, bow = 0.01 }` adds to the moment out of the plane what the
  axial force of the strip causes when it bends between its ends. `stiffness` is that of the cracked
  section out of the plane, N·m², and `length_factor` is optional: with floors that hold the wall,
  use one strip per story. The strip needs a place near its middle. As in columns, methods that
  already bend the members reject it. It takes the whole width for the axial force, so a compressed
  edge that can buckle alone needs its own check.
- Build the bars of `section` and the areas of `ties`. Bars that are in both are placed once, but a
  smaller area in `ties` does not let you remove bars from `section`. Without `section`, `outside` has those forces and `API-W-UNCHECKED-SHEAR` warns.

`concrete_trusses` has, for each truss and strip, the case that loads it most, `utilization`, demand
over strength, and one set of bar forces that balances it, with the use of the nodes if it has
`concrete`. [Example](../crates/engine-api/fixtures/input/valid/concrete-trusses.json).

**Slabs.** `slabs` takes the bending and the torsion of shells to bars in two directions:

```toml
[[concrete_design.slabs]]
  id = "floor"
  shells = [201, 202, 203]
  along = [1, 0, 0]              # first bars; the others are normal to them, or along `across`
  sections = ["slab_x", "slab_y"]
  strength = ["1.2D+1.6L"]
  centers = true
```

- `concrete_slabs` has in `required` the largest moment that the bars of each face and direction
  need, N·m per meter, with the torsion and the least steel (Wood and Armer), and where it is.
- `sections` is optional: the section with the bars along each direction. Its width goes along local
  y, and can be any, such as 1 m or the spacing of the bars. The thickness goes along z, with the
  top face on the +z side. For a `rectangle`, that is `height` for the width and `width` for the
  thickness.
- `strength` compares the bars of both sections in every direction: up to 1 they resist. If a section
  has options, the engine takes the least bars that cover the moments of `required`, in `chosen`.
- The local axes of the shells do not matter. `up` is the direction that the top face looks at, Z
  without it: give it for a wall or a tank.
- Forces in the plane count when they stretch the bars, with their shear: the section resists the
  moment that this tension leaves. `tension` has the largest one. Compression counts as zero.
- `shear` in a section, with `plain.z` or a web along z, gives the strength to the shear of the
  slab. `concrete_slabs` has in `shear` where it is closest to it. Without it, the engine warns.
- `shear_tension = true` adds to the bars the tension of the struts of shear, as in members and walls.
  The shear at each point goes with its direction to the bars of both. With `plain` there is no truss and it adds
  nothing. In the bands of a column it counts no shear, since the slab punches there. Many codes ask for no more
  steel than the largest moment does: there, leave it out and extend the bars.
- `service` names the cases for `concrete_stress`, `steel_stress`, and `crack_width`, with the
  `service` of the sections. The bars of each direction take their moment with the torsion.
- Without `centers` it takes the center and the corners of each shell. The moment over a column
  grows without limit with a finer mesh, so there use `columns` with `bands`.
- With a spectrum, every combination of the extremes counts, which is on the safe side.

**Slabs with ribs.** `slabs` also takes shells with a `ribbed` section
([below](#7614-shells-of-layers-with-ribs-or-of-known-stiffness)), of joists or waffles. Each direction
has the section of what holds its bars:

- Along ribs, it is the T of one rib: as wide along y as their spacing, and as deep along z as the rib
  with its slab. In a direction without ribs it is a strip of the solid slab. The engine checks both
  sizes and which side is up.
- `along` follows the ribs, the local x or y of the shells, and `across` is left out.
- The moments go from the plane of the nodes to the middle of the depth of each direction, and the
  torsion to that of the solid slab.
- Each rib takes the shear along it, and chooses its own stirrups. `shear` has in `direction` the bars
  whose ribs are closest to their strength.
- Put the solid zone around a column in another slab, with its own `sections` and its `columns`. Its
  border with the ribs is not a free edge. A perimeter that would leave the solid zone gives an error, so
  widen the zone.
- The slab also bends from rib to rib under its own load, and these moments are not in the results of the
  shells. Compare it as a strip 1 m wide, continuous over the ribs, with `members`.

**Deflection of a slab.** `deflections` finds how much a slab goes down once it cracks, creeps, and
shrinks. It works with solid and ribbed slabs, only with `linearStatic`:

```toml
[concrete_design.slabs.deflections]
  states = [
    { id = "all", load = "D+L" },
    { id = "before", load = "D" },
    { id = "stays", load = "D+0.3L", cracked_by = ["all"] },
    { id = "years", load = "D+0.3L", creep = 2.0, shrinkage = 3e-4, persistence = 0.5, cracked_by = ["all"] },
  ]
  # What stays for years, the rest of the live load, and less what came before the partitions.
  sums = [{ id = "after the partitions", terms = [
    { state = "years", factor = 1.0 },
    { state = "all", factor = 1.0 }, { state = "stays", factor = -1.0 },
    { state = "before", factor = -1.0 }] }]
  chords = [{ id = "C1-C6", nodes = [1, 85] }]
```

- A **state** is the slab under one case or combination. The engine solves the structure again, with the
  stiffness that the cracks leave in each shell, until moments and cracks agree.
- `sections` need `service.curvature`, with the strength of the concrete in tension, and materials with
  `service_modulus`: that of the load when it comes, without creep.
- `creep` is the strain of creep over the elastic one, and divides that modulus by `1 + creep`. `shrinkage`
  and `persistence` take the place of those of the sections.
- `cracked_by` names earlier states whose cracks stay. Without it, a state only has the cracks of its own
  load. Cracks open with the concrete without creep.
- A **sum** adds states with their factors, as the deflection that the partitions see.
- A **chord** measures from the straight line between two nodes, as two columns, at the nodes of the slab
  on it. The other deflections start where the model has the nodes without load, so they include how much
  the columns shorten.
- `with_slabs = ["zone"]` names other slabs of the design that crack in the same analysis, each with its bars:
  the solid zones of a slab with ribs, or the panels of the floor with other bars. The results are then those of
  all of them. A slab that nobody names stays whole and without creep, and the floor deflects less than it should.
- `with_members = [1, 2]` names beams and columns that crack too, each with its sections of
  `concrete_design.members`, which need `service.curvature`. Their bending stiffness then comes from those
  sections at several places along them, with their axial force, and not from the `Iy` and `Iz` of the
  model. Their torsion and axial stiffness stay those of the model. **Name the beams that hold the slab:** in a floor of
  two by two bays of 6 m, on beams of 0.3 by 0.5 m and with 14 kN/m², the deflection went from 12.5 to
  21.2 mm when they cracked.
- `member_stiffness = [{ members = [3], factor = 0.35 }]` in a state gives what a member that is not there keeps,
  for its own cracks and creep. The rest of the structure stays linear.
- `service_yield` in a steel is the stress at which its bars yield in service. Without it they stay elastic,
  which is right for the loads of every day. With it, the slab and the members share their moments again
  when some bars yield, and a load that they cannot resist gives an error.

`deflections` of `concrete_slabs` has, for each state and sum, the largest deflection with its node and that of
every node, positive away from the top face. A state also has the share of cracks of each shell and of each of
`with_members`.

Every shell bends as its center does, so compare two meshes. **A load just over the one that cracks the slab
needs care,** because the slab itself changes a lot there. One 6 m wide and 0.2 m thick on four sides goes
down 3.3 mm with 11 kN/m² and about 24 mm with 14 kN/m². In between, a mesh that finds a moment 2 % larger gives another
deflection: 4.1, 11.4, and 17.8 mm with 12, 12.5, and 13 kN/m² and 12 shells per side. Far from there the mesh hardly
matters: 40.7, 42.0, 42.5, and 42.6 mm with 18 kN/m² and 6, 12, 24, and 48. If two meshes do not agree, the
deflection is that sensitive to the load and to the strength of the concrete too. For the largest one that it can
have, give a small `tensile_strength` and a `persistence` of 0, or in `cracked_by` a state with the load of the works.

A tension in the plane of the slab opens its cracks, but the bending that it adds to bars off the middle does not count.
Bars of a slab that twists hold its cracks at an angle: against an element that integrates the thickness, a cracked slab differed by up to 7 %. The
push that fixed sides give to a cracked slab does not count, nor does the shortening that shrinkage leaves in
its plane, which can crack a slab between stiff walls.

**Columns of a slab.** `columns` shares the moments over each column and compares its punching:

```toml
[[concrete_design.slabs.columns]]
  id = "C1"
  node = 1
  size = [0.4, 0.4]              # along the first bars and normal to them; or `diameter`
  bands = [2.5, 2.5]             # width that shares the moment of the bars of each direction

  [concrete_design.slabs.columns.punching]
    corners = "square"           # or "rounded"
    moment_shares = [0.4, 0.4]   # part of each moment that the shear around the column carries
    overhang = 0.2               # what the slab goes beyond its shells at the free edges
    perimeters = [{ distance = 0.085, depth = 0.17, strength = 1.1e6 }]
```

- Inside the bands, each section is compared with the mean moment over the width, from the faces of
  the column outward. Every code says how wide they are.
- The shear and the moments of punching are what the node gives to the shells of the slab. They
  count the columns above and below, the supports, and the beams, and with a spectrum they come from
  each mode. The load inside the perimeter is not taken off, which is on the safe side.
- The free edges and the openings come from the shells. A perimeter near an edge takes the shortest
  way. `opening_distance` leaves out the openings farther from the faces.
- `reinforcement` in a perimeter adds the rows that cross it: `area` of a row around the column,
  `spacing` between rows, `strength`, and `strut_cot`.
- The code gives the distances, the strengths, and the shares. `punching` of `concrete_slabs` has the
  stress, its place, and its use.

[Example](../crates/engine-api/fixtures/input/valid/concrete-slabs.json). Derivation and limits:
[ENG-SEC-010](../provenance/ENG-SEC-010.md) and [ENG-SEC-011](../provenance/ENG-SEC-011.md).

In a response spectrum, give the group of a wall that is not parallel to X or Y the same `along` in
`model.groups`. Otherwise its shear is the bound that the extremes along X and Y give, which can be
larger than the real one.

Full examples: [checks](../crates/engine-api/fixtures/input/valid/concrete-design.json),
[options, slenderness, and deflections](../crates/engine-api/fixtures/input/valid/concrete-reinforcement.json),
[capacity design](../crates/engine-api/fixtures/input/valid/concrete-capacity.json),
[walls](../crates/engine-api/fixtures/input/valid/concrete-walls.json), and
[a coupling beam](../crates/engine-api/fixtures/input/valid/strips.json).
Derivation and limits: [ENG-SEC-005](../provenance/ENG-SEC-005.md),
[ENG-SEC-006](../provenance/ENG-SEC-006.md), [ENG-SEC-007](../provenance/ENG-SEC-007.md), and
[ENG-SEC-008](../provenance/ENG-SEC-008.md).

### 7.6. Footings under a structure

`foundations`, beside `analyses`, takes the reactions of an analysis in space to rigid rectangular
footings and compares them with the ground. It is experimental, and `footings` of the results has the
worst case of each check:

```toml
[[foundations.footings]]
  id = "A"
  node = 1                       # with a support in Uz; it is at the top face
  size = [2.4, 2.0]              # along `along`, X by default, and normal to it
  thickness = 0.5
  weight = 90e3                  # of the footing and what lies on it
  depth = 1.2
  overburden = 20e3              # effective stress at the base before building
  soil = "clay"
  strength = ["dead", "lateral"]

[[foundations.soils]]
  id = "clay"
  pressure = 300e3
  sliding = { friction = 0.45, adhesion = 2e3 }
  bearing = { methods = ["meyerhof", "vesic"], cohesion = 15e3, friction_angle = 0.45, unit_weight = 18e3 }

[[foundations.weight_factors]]
  from = "lateral"
  factor = 1.2

[foundations.settlement]
  service = ["dead"]

  [[foundations.settlement.layers]]
    thickness = 2.0
    modulus = 30e6
    poisson = 0.3
    unit_weight = 18e3
```

- `pressure` and `contact` allow part of the base to lift. `overturning`, `sliding`, `uplift`, and
  `bearing` compare a demand with what resists it: up to 1 in `utilization` it resists. `unstable`
  names the cases that the ground cannot balance. `pressure`, `contact`, and `bearing` come only from cases
  in equilibrium: a case of a spectrum that tips in one sense does not stand in the other. So **look at
  `unstable` before any `utilization`**. Without a case in equilibrium they are missing.
- `bearing` has one entry for each of `terzaghi`, `meyerhof`, `hansen`, and `vesic` asked for.
  `resistance_factors` multiplies what resists. For loose or soft ground, `local_shear = true` takes two
  thirds of the strength, or `rigidity = { shear_modulus = 4e6 }` uses the stiffness of the ground. For
  sand in an earthquake, `seismic = { from = ["quake"], horizontal = 0.15 }` counts the inertia of the
  ground in those cases.
- `settlement` counts every footing at the center of each one, and `distortion` is the largest slope
  toward another. It needs all the bases at one level, with sides parallel to X and Y, and cases whose
  forces act together: a combination, but not the extremes of a spectrum.
- With a spectrum, every combination of the extremes of the reactions counts, as if they acted together.
  When a check may be worse between them, such as the bearing capacity or the shear of a lifted base, the
  engine searches there too. The search is not a bound; ENG-GEO-010 gives its measured error.
- `results_by_case = true` in a footing adds `cases`, one for each case of `strength` with every check
  above, and also the load on the ground, the `plane` `[a, b, c]` of the pressure
  `max(0, a + b·x + c·y)`, the pressure at the `corners`, the `contact_polygon`, and the overturning
  about each of the four `edges`; `axis` says which side the edge follows. A case of
  `settlement.service` has its `settlement` and `distortion` there. Places are from the node, along the
  sides of the footing. With a spectrum, each check has its worst state, and the load and the contact
  are those with the largest pressure.
- `strip = true` in a footing says that it is a slice, across, of the long footing of a wall. `size` has
  its width, along `along`, and the length of the slice, and the node, the forces of the wall on it. Its
  ends are not edges to tip about, and the capacity of the ground is that of an endless footing. It
  cannot take a moment along the wall, punching, springs, or a pull-out, which depend on
  the whole length; the lever of a push along the wall down to the base goes to its ends, and is not
  counted. In
  `concrete_design` its `size` is the thickness of the wall and the length of the slice.
  For a wall that bends in its plane, give the whole footing, without `strip`: `size` is then its width
  and its length, also in `concrete_design`.
- `strip_length = 12.0` is the length of that whole footing, m, with the slice at its middle. Only
  `settlement` needs it: the footing settles with all its length, and the others count it.
- Footings do not change the stiffness of the supports. For that, use springs.
- `more_nodes = [2]` puts more columns on the same footing. `[[foundations.straps]]`, with an `id` and
  two `footings`, joins them with a rigid beam that centers the ground under each one, as for a column at
  the edge of a lot. Its `weight`, N/m, acts on the stretch between the footings, with the factor of
  `weight_factors`.
- A footing can have two straps, as under a column at the corner of a lot, if they are at 30° or more from
  the same line. Then the pressure under it is even. With three straps, or in a row of footings, the
  stiffnesses of the beams and of the ground share the load, and the engine rejects it: put the beams in
  the model as members, over the springs of `base_springs`.

`footings` in `concrete_design` compares their concrete, and `concrete_footings` has the results:

```toml
[[concrete_design.footings]]
  footing = "A"
  size = [0.4, 0.5]              # of the column, along the sides of the footing; or `diameter`
  strength = ["dead", "lateral"]
  service = ["dead"]
  sections = ["strip", "strip"]  # with the bars along each side
  shear_distances = [0.43, 0.43] # from the faces of the column
  punching = { corners = "square", moment_shares = [0.4, 0.4], perimeters = [{ distance = 0.215, depth = 0.43, strength = 1.2e6 }] }
```

- The moment is that at the faces of the column, and both the moment and the shear are the mean over
  the width of the footing. Sections go as in `slabs`, and with options the engine takes the least bars
  that resist.
- The weight of the footing and the water do not bend it when they press the ground evenly.
- The pressure inside a perimeter of punching is taken off. A perimeter that goes beyond every side
  does not punch.
- `shear_tension = true` adds to the bars the tension of the struts of shear, at `shear_distances` from
  the column. At its faces the struts fan out and the moment is enough. If that distance is at least half
  the lever arm times the cotangent of the struts, the moment at the face always governs. With `plain`
  there is no truss and it adds nothing.
- `bands = [2.0, 1.2]` puts the bars of each direction in a width centered on the column, across them, and
  they take the whole moment of the footing. Without it they are spread over the whole width.

- `results_by_case = true` adds `cases`: the bending, the shear, the punching, the stresses, and the crack
  of each case of `strength` and `service`, with the bars that all of them take.
- `cuts = [{ direction = "along", at = 0.6 }]` asks for the moment and the shear in any section, `at` m
  from the node along that side, in every case of `strength` and `service`, and `stations = 21`, for as
  many even sections along both sides, in `force_diagrams`. They are per unit width of the footing.
  Positive moment stretches the bottom, and positive shear pushes up what is before the section. Each
  value is a pair, the least and the largest: with a spectrum they are not equal. The weight of the
  footing and the water are in them. With a row of columns, across it there is one line for each `node`,
  in the width of its bars.

With several columns, each of the others goes in `more_columns`, and the beam of a strap has its own table:

```toml
[[concrete_design.footings]]
  footing = "row"
  size = [0.4, 0.5]
  strength = ["dead"]
  bands = [2.4, 1.4]
  more_columns = [{ node = 2, diameter = 0.5 }]

[[concrete_design.straps]]
  strap = "tie"
  columns = [{ size = [0.4, 0.5] }, { size = [0.4, 0.5] }]
  section = "strap"              # its local x goes along the strap, and z up
  strength = ["dead"]
  shear_distance = 0.8
  results_by_case = true         # optional
  stations = 21                  # optional
```

- The columns must be in a row along one side. Along the row the footing is a beam, and `at` says where
  each value is, from the first node. Across it, each column takes its own load in its width of `bands`,
  and `node` says which one governs.
- `concrete_straps` compares the beam as a member: `strength`, `plain` or the web, and service. Its
  footings can also go in `footings`, without `punching`, because the beam carries part of the load.
- In a strap, `results_by_case = true` adds `cases`, each with the checks of one case of `strength` or
  `service` and the bars that all of them take. `stable` is false if a footing joined to it lifts.
- `stations = 21` adds `force_diagrams`, the whole moment and shear in each case, in 21 even sections and
  in those that can govern: the faces of the columns, `shear_distance` from them, the edges of the
  footings, the largest values and, when the forces act together, the zeros. `at` is from the center of
  the first footing toward the second, and `position` goes from 0 to 1. Where the forces jump there are
  two sections, with `beside` `before` and `after`: at the center of each column and at that of a footing
  with another strap. The signs and the pairs are those of `cuts`. Under a column the moment can be
  larger than the one compared, which is taken at its faces. Without `section` there are only diagrams.
- With a spectrum the extremes of several columns have too many combinations, so the engine searches for
  the worst one of each check. ENG-GEO-019 gives its measured error.

Examples: [single footings](../crates/engine-api/fixtures/input/valid/foundations.json),
[a combined footing and a strap](../crates/engine-api/fixtures/input/valid/combined-foundations.json), and
[a corner with two straps](../crates/engine-api/fixtures/input/valid/strap-corner.json).
Derivation and limits: [ENG-GEO-010](../provenance/ENG-GEO-010.md),
[ENG-GEO-019](../provenance/ENG-GEO-019.md), [ENG-GEO-031](../provenance/ENG-GEO-031.md), [ENG-GEO-020](../provenance/ENG-GEO-020.md), [ENG-GEO-007](../provenance/ENG-GEO-007.md),
[ENG-GEO-008](../provenance/ENG-GEO-008.md), and [ENG-GEO-009](../provenance/ENG-GEO-009.md).

### Footings with given forces

The method `footings` does the same checks without a structure. The model, `cases`, and `combinations`
are empty, and `options` has the forces; the rest of its fields are those of `foundations`, also
`piles`, with `concrete_design` for the concrete:

```toml
[analysis]
  method = "footings"

  [[analysis.columns]]
    node = 1
    at = [0.0, 0.0]              # global X and Y, m

  [[analysis.cases]]
    id = "1.2D+E"

    [[analysis.cases.forces]]
      node = 1
      force = [4e3, 0.0, -540e3]      # what the column gives, global axes, N: it presses down
      moment = [0.0, 10e3]            # about global X and Y, N·m
      force_swing = [45e3, 30e3, 60e3]
      moment_swing = [40e3, 80e3]

  [[analysis.footings]]
    id = "A"
    node = 1
    size = [2.4, 2.0]
    thickness = 0.5
    strength = ["1.2D+E"]
    results_by_case = true
```

- Every case gives the forces of every column, at the top of its footing. `strength`, `service`, and
  `weight_factors` name these cases, which are taken as they are: combine them before.
- `force_swing` and `moment_swing` are how far each component goes to both sides of its value, as with the
  extremes of a spectrum. They do not happen at once, so the checks take every combination of signs and
  look between them, as for a spectrum of a structure. A case with a swing cannot be in
  `settlement.service`.
- They work also in footings with `more_nodes` and in those of `straps`, with `concrete_straps`. Give the
  swing of every component of every column, each the largest of its own. **The engine takes the columns as
  independent**: any signs together, also those that lift one column and press the other. So it covers
  whatever the real correlation is, and it can be well on the safe side. Never combine the columns
  before, nor leave a swing out because it seems small: a missing one is zero. If you know states that
  happen at once, such as those of each mode or instant, give each one as a case without swings.
- When some state of a case has no equilibrium, `unstable` names it: the footing fails there. `pressure`,
  `contact`, `bearing`, and its concrete leave out the whole case. `overturning`, `sliding`, and `uplift`
  keep it, because they show how it fails, but they are not its worst ones: the search stops at the failure.
  If no case of `strength` stands, its concrete has no bars chosen nor anything compared.
- `piles` puts groups of piles under the columns, with `group_supports`, as under a structure: footings
  and pile caps go in one document. A case with a swing is a spectrum for them, with the same conditions:
  one column in the group, and heads whose stiffnesses are numbers.
- The results are in `footings`, `concrete_footings`, `concrete_straps`, `piles`, and `pile_groups`, the
  same as beside an analysis, to the last digit.

[Example](../crates/engine-api/fixtures/input/valid/footings.json). Derivation and limits:
[ENG-GEO-020](../provenance/ENG-GEO-020.md) and [ENG-GEO-030](../provenance/ENG-GEO-030.md).

### 7.6.1. Retaining walls

`retainingWalls` checks walls with their soil, per metre, without a structure: the model, cases, and
combinations must be empty. `walls` stand by their weight: cantilever, gravity, counterfort, tied, and
reinforced soil walls. `propped_walls` are held by floors, struts, or anchors. In TOML:

```toml
[analysis]
method = "retainingWalls"
[[analysis.walls]]
id = "road"
toe = 1.1
heel = 2.4
base_thickness = 0.6
unit_weight = 24e3
stem = { height = 4.6, top = 0.3, back_batter = 0.25 }
backfill = { height = 4.6, layers = [{ thickness = 6, unit_weight = 18e3, friction_angle = 0.55 }] }
plane_pressure = { method = "rankine" }
stem_pressure = { method = "coulomb", wall_friction = 0.35 }
soil = "sand"
strength = ["basic"]
[[analysis.cases]]
id = "basic"
factors = { concrete = 1, heel_soil = 1, earth = 1 }
[[analysis.soils]]
id = "sand"
sliding = { friction = 0.6 }
```

**Pressures.** `plane_pressure` acts on the vertical plane through the tip of the heel, for the
stability and the base, and `stem_pressure` on the back of the stem. Each takes `at_rest`,
`intermediate`, `rankine`, `coulomb`, or `coefficients`, one per layer. `intermediate` is between
Rankine and at rest: `rest_share` goes from 0, active, to 1, at rest. `seismic` adds the push of an earthquake,
by Mononobe-Okabe or with `seismic_increments`, at the height that `height_ratio` says.

**Cases.** Each one has a factor for every action that the wall has. A missing one is an error, and
0 leaves the action out. The pushes are `earth`, `surcharge`, `water`, and `seismic`; the weights,
`concrete`, `heel_soil`, `toe_soil`, and `surcharge_weight`. `uplift`, `inertia`, and `passive`
complete them. For the vertical earthquake, factor the weights.

**In front.** `front` gives the soil over the toe and its water. With `passive` it also resists the
sliding, on the base and on the key; its `factor` is the part that counts. Its `pressure` takes the same
methods, or `coefficients` that you give; `pressures`, instead, are typed ones, Pa, linear between two
depths from the surface in front: `[{"top": 0.5, "bottom": 1.5, "at_top": 27000, "at_bottom": 81000}]`.
If only the force is known, `passive` of the wall, N/m, adds it to what the base resists; the factor of
`resistance_factors.sliding` multiplies both. The factor `passive` of a
case is something else: that pressure as a load, which bends the key and tips the wall. The moment
of the passive pressure on the base, which helps, is left out.

**Water.** With water above the underside of the base, `uplift` is required. `[0, 0]` says that
nothing lifts the wall.

**Concrete.** `concrete` names the cases of `strength` and `service` and the sections: `stem`, a list
of heights, `toe`, `heel`, and `key`. The sections are those of 7.4, 1 m wide or of any width along
y, with the thickness along z. Local +z is the back of the stem and of the key, and the top of the
base. A section with `options` takes the least bars that resist. At the foot of the stem and in the
base, `shear_distance` is where the shear is compared. In `utilization` the moment, the axial force,
and the tension of `shear_tension` grow together.

**Gravity walls.** `courses`, instead of `stem`, are rectangles from the base up: gabions, masonry, or
concrete, each with its `width`, `setback`, and `unit_weight`. The soil behind rests on their steps.
`joints` compares sections without bars, of courses or of a `stem`: how far the force is from the
middle, the compression, the tension, and the shear. With `tension` the section stays whole, as plain
concrete; without it, it opens, as gabions or a dry joint.

**Counterforts.** `counterforts = { spacing = 3, thickness = 0.4, poisson = 0.2, heights = [0, 2] }`
joins the stem to the heel with triangular walls behind it. The result gives the largest moments of
the stem and of the heel as slabs held on three edges, the forces of one counterfort at each of
`heights`, and what the stem and the heel pull from it. The moment `counterfort` is the mean over a
tenth of the shorter side of the slab: at the corner the elastic moment has no limit. The toe is still
a cantilever, compared in `concrete`.

**Ties.** `ties` pull the wall toward the soil with the `force` that you give, per metre, as that of
their lock-off, and `top_load` presses the top of the stem. Neither takes part in the active pressure:
if the ties keep the wall from moving, use `intermediate` or `at_rest`. The anchor itself is checked in
`sheetWalls` (7.6.10).

**Basements and rows of anchors.** Each of `propped_walls` is a beam on supports that do not move, with
its foot `fixed` or `pinned`:

```toml
[[analysis.propped_walls]]
id = "basement"
pieces = [{ height = 3, thickness = 0.3 }, { height = 3.4, thickness = 0.4 }]
unit_weight = 24e3
supports = [{ depth = 0.1, load = 40e3, eccentricity = 0.05 }, { depth = 3.1, load = 45e3 }]
foot = "fixed"
backfill = { layers = [{ thickness = 8, unit_weight = 18e3, friction_angle = 0.56 }] }
pressure = { method = "at_rest" }
seismic = { horizontal = 0.2, methods = ["wood", "candia_sitar"] }
footing = { front = 1, back = 0.5, thickness = 0.5, slab = true }
strength = ["still", "shaken"]
```

It gives the reaction of each support, the forces of the foot, the largest moment that stretches each
face and the largest shear of every span, the strip under the wall, and the sections of `concrete`.
Calculate `fixed` and `pinned` if the foot is between both. `pressures` takes a diagram as it is: the
apparent pressures of an excavation with several rows of anchors, for example.

**Reinforced soil.** `reinforcement` in a wall is the soil on its heel with layers of geogrid, strip,
or bar mat. The wall has `base_thickness` 0, `toe` 0, and a `stem` as high as the backfill, which is
the facing:

```toml
[analysis.walls.reinforcement]
unit_weight = 20e3
friction_angle = 0.593
kind = "extensible"        # geogrids and geotextiles; steel is "inextensible"
method = "simplified"
stress_ratio = [1, 1]      # over the active coefficient, at the top and from transition_depth down
strength = ["strength"]    # cases
layers = [
  { depth = 0.6, strength = 30e3, connection = 25e3, pullout = [0.9, 0.9] },
  { depth = 1.8, strength = 30e3, connection = 25e3, pullout = [0.9, 0.9] },
]
```

The whole mass is checked as a block with `strength` of the wall: contact, sliding, overturning, and
bearing. Each layer is checked for the tension that breaks it, its connection with the facing, and
the length behind the line of greatest tension that keeps it from pulling out. All strengths are per
metre of wall and already reduced: divide the strength of a strip by its horizontal spacing.
`pullout` is the force over the vertical stress and the embedded length, both faces included.

| `method` | Vertical stress on a layer | Use it |
| --- | --- | --- |
| `simplified` (Allen and others, 2001) | The weight above | Any reinforcement, level or sloping ground |
| `coherent_gravity` | With the tilt that the thrust behind gives to the mass | Steel, level ground |

With an earthquake, the inertia of the wedge is shared equally among the layers, and `seismic_pullout`
says what part of the pullout is left. The reinforced soil must be drained. A slip surface that cuts
some layers and leaves the mass behind is not in this method: check it in `slopes` (7.6.10), with each
layer as one of its `anchors`.

**Earthquake on a basement.** No method is accepted by all. Name one or several, and each case where
the earthquake acts is calculated once with each:

| `methods` | Force that it adds | Use it |
| --- | --- | --- |
| `wood` (1973) | `k·γ·H²` at 0.6 H | Stiff wall on rock or very firm ground, as an upper bound |
| `ostadan` | From the response `spectral` of the soil column, at about 0.6 H | Stiff box on firm ground |
| `seed_whitman` (1970) | `0.375·k·γ·H²` at `height_ratio` | Wall that yields; **unsafe** for a stiff wall on firm ground |
| `mononobe_okabe` | Active wedge, at `height_ratio` | As `seed_whitman`; it has no solution when the friction angle does not exceed `atan k` |
| `candia_sitar` (2013) | `0.34·k·γ·H²` at H/3 | Basement on soil that moves with it, as in its centrifuge tests; not on rock |

None of them has the inertia of the floors above, liquefaction, or the water that moves with the
earthquake. The inertia of the wall is added with the factor `inertia`.

**Breakdown.** `breakdown = true` in a wall adds `breakdown` to its result, with every action apart
and without its factor: `base`, with the moments about the tip of the toe; `stem`, at its foot;
`toe` and `heel`, at the faces of the stem; and `pressures`, along the vertical plane and the back
of the stem, with `crack_depth`. `cases` adds them up with the factors of each case that the wall
names: the forces on the base, the moments about both tips, the `plane` `[a, b]` of the contact
pressure `max(0, a + b·x)`, the foot of the stem, and the toe and the heel with the ground under
them. `stations = 11` beside it gives the diagrams of each case, to decide where the bars end:
`stem_stations`, up from the foot, and `toe_stations` and `heel_stations`, from the face of the stem.

`API-W-UNCHECKED-WALL` lists what the input leaves without a check. `API-W-PASSIVE-FRICTION` says
that a passive Coulomb pressure has a wall friction above a third of the friction angle: it resists
more than the ground does. `unstable` names the cases that something in the ground cannot balance. Without
any case in equilibrium, the toe and the heel have no section and no bars.

Examples: [cantilever](../crates/engine-api/fixtures/input/valid/retaining-walls.json), and [gravity,
counterfort, tied, and propped](../crates/engine-api/fixtures/input/valid/gravity-walls.json).
Derivation and limits: [ENG-GEO-021](../provenance/ENG-GEO-021.md),
[ENG-GEO-022](../provenance/ENG-GEO-022.md) for the reinforced soil,
[ENG-GEO-016](../provenance/ENG-GEO-016.md), and [ENG-GEO-014](../provenance/ENG-GEO-014.md).

### 7.6.2. Steel connections and base plates

`connections` checks pieces of steel connections, without a structure: the model, cases, and
combinations must be empty. Each type of piece has its own list, each piece its own `actions`, and an
`id` names one piece in all the lists. In TOML:

```toml
[analysis]
method = "connections"
[[analysis.groups]]
id = "web bolts"
method = "elastic"
[[analysis.groups.bolts]]
grid = { count = [2, 3], spacing = [0.07, 0.08], center = [0.08, 0] }
diameter = 0.022
strength = { shear = 120e3 }
[[analysis.splices]]
id = "splice"
section = { depth = 0.45, widths = [0.19, 0.19], flanges = [0.0146, 0.0146], web = 0.0094 }
sharing = "elastic"
flange_strengths = [600e3, 600e3]
web_group = "web bolts"
[[analysis.splices.actions]]
id = "wind"
shear = 110e3
moment = 160e3
```

The input gives strengths, stresses, and curves with every factor of the code. x and y are in the plane
of the connection, and z comes out of it: a positive z force separates the parts. Moments follow the
right-hand rule.

| List | Checks |
| --- | --- |
| `groups` | Bolts, in a `grid` or as loose `points`, and welds, alone or together. `elastic` takes any action and gives forces, stiffness, and bearing and tearing of `plates`; `instantaneous_center`, the strength in the plane with the `curve` of each connector |
| `base_plates` | Rigid plate with uplift, axial force, and two moments: pressure, anchors, and bending of the plate at the sides of `column`. With `friction`, `lugs`, `concrete`, and `anchorage`, also its shear and the concrete: see below |
| `tees` | Prying of a T-stub, plastic and elastic, for one bolt |
| `held_bolts`, `end_plates`, `tube_faces` | Yield lines with patterns that the engine searches |
| `yield_lines` | A mechanism that you draw with flat pieces |
| `block_shears`, `whitmore_sections` | Plates with holes, and the width that works at the end of a joint |
| `gussets`, `splices`, `shear_plates`, `double_angles` | Forces in each piece by equilibrium |
| `panels` | Shear and stiffness of a panel zone |
| `joints` | Rows of components in series and in parallel: strength, stiffness, and moment against rotation |
| `web_forces` | Force across the flange of a member: the web yields, cripples, or buckles, the flange bends, and stiffeners take the rest |
| `sections` | Section of a member or a plate, whole and without its holes, and the buckling of the plate beside it: splice plates, coped webs |
| `ties` | Bar or plate in tension or compression: gross and net area, shear lag, and buckling |
| `tube_joints` | Two branches with a gap on a rectangular chord, as in a K joint: face, punching, branches with their moments, and shear in the gap. Or two that overlap: branches, and shear along the chord |
| `round_joints` | Round chord with its branches: bending as a ring, fits of tests for each load, and punching |
| `beam_hinges` | Beam that yields away from its columns: moment of the hinge, and forces at the face and at the axis |
| `column_beams` | Columns of a joint against its beams, with their axial forces |
| `layouts` | Spacing and edge distances of bolts and welds, against the limits that you give |
| `balances` | What the forces of several pieces leave at a node |
| `column_flanges` | Flange of a column that up to four rows of bolts pull, by yield lines, with or without a continuity plate |

**Forces that go to groups.** `gussets`, `splices`, `shear_plates`, and `double_angles` name groups and
send them their forces, in the axes of the connection, whose origin the schema gives for each type. The
group has one more row for each of them, with `piece`, and the connection says when the group governs.

**Forces that go to any piece.** `splices` and `beam_hinges` also have `sends`, which gives one of their
forces to other pieces in the same way, so that nobody copies results into a second document:

```toml
[[analysis.beam_hinges.sends]]
part = "with_gravity"
to = ["flanges"]
[[analysis.splices.sends]]
part = "top"
to = ["flange tie", "column web"]
[[analysis.splices.sends]]
part = "bottom"
to = ["flange tie"]
factor = -1
```

| Sender | `part` |
| --- | --- |
| `splices` | `top`, `bottom`, and `web`: what the plates take across the joint |
| `beam_hinges` | `with_gravity` and `against_gravity`: shear and moment at the face of the column |

Each force becomes an action of the piece that takes it, behind its own ones, with the `id` of the action
that made it. Its row has the `piece` and the `part` that it comes from, and `left_out` with what this type
of piece does not take. What governs there also counts for the sender. All the lists take them except
`base_plates`, `gussets`, `panels`, `tube_joints`, `round_joints`, `column_beams`, `layouts`, and `balances`; a splice takes those of a hinge, so a
splice with `sharing = "flanges"` turns the moment of a hinge into the forces of its flanges. `factor`
multiplies the force, as 0.5 for one plate of two, and −1 turns it round for a piece that only takes
pulls. A panel zone needs both beams at once: name their hinges in `beams`, as in `column_beams`.

**A splice with all six forces.** With `lateral = true`, the flanges of a splice also take
`lateral_shear`, `lateral_moment`, and `torsion`. The web takes none of them: it is thin, and its bolts let
it turn. Each flange then has an axial force, a shear, and a moment in its own plane, in `flanges`, and
`sends` gives them to its bolts and to its plates:

```toml
[[analysis.splices]]
id = "splice"
section = { depth = 0.45, widths = [0.19, 0.19], flanges = [0.0146, 0.0146], web = 0.0094 }
sharing = "elastic"
lateral = true
web_group = "web bolts"
sends = [
  { part = "top", to = ["top bolts", "top plate"] },
  { part = "bottom", to = ["bottom bolts", "bottom plate"] },
]
[[analysis.splices.actions]]
id = "wind"
moment = 160e3
lateral_shear = 12e3
lateral_moment = 4e3
torsion = 900
```

The group of a flange goes in its plane seen from above, with its bolts at their distance from the joint,
so the shear also turns them. Its plates go in `sections`, with their width as height. Without `lateral`,
these three forces are an error, and `connection_design` leaves them in `left_out`.

**What governs.** `governing` has the action, the `limit`, the `index` of the bolt, weld, or side, and
the `utilization`: the part of the strength in use when the whole action grows, up to 1. Each piece has
its own, and `connections.governing` is the worst of all. Without a strength there are forces and no
`governing`. Look at `unstable` first: it names the actions that nothing balances, which `governing`
does not count. Nor does it count `unmet`, with the layouts and balances that pass a limit.

**Spacing and edges.** `layouts` measures where the bolts and welds are, and compares each size with the
limit of your code, m. It takes those of a `group`, or its own `grid`, `points`, and `welds`, and has no
actions:

```toml
[[analysis.layouts]]
id = "tab"
group = "tab bolts"
least_spacing = 0.0535
column_spacing = { most = 0.15 }
edges = [
  { ends = [[-0.06, 0.15], [0.04, 0.15]], least = 0.026, most = 0.12 },
  { ends = [[0.04, -0.15], [0.04, 0.15]], least = 0.04, most = 0.12 },
]
```

| Size in the results | Between | Limit in the input |
| --- | --- | --- |
| `least_spacing` | The two nearest bolts, in any direction | `least_spacing` |
| `least_row_spacing`, `most_row_spacing` | Neighbors along a row, which goes at `angle` from x | `least` and `most` of `row_spacing` |
| `least_column_spacing`, `most_column_spacing` | Neighbors along a column | `least` and `most` of `column_spacing` |
| `least_edge`, `most_edge` | An edge and its nearest bolt | `least` and `most` of each one of `edges` |
| `least_weld_edge` | An edge and the line of its nearest weld | `least_weld` of each one of `edges` |
| `least_weld_length`, `most_weld_length` | The ends of a weld, along its path | `least` and `most` of `weld_length` |
| `least_weld_spacing` | The lines of the two nearest welds | `least_weld_spacing` |

Each entry of `sizes` has its `value`, its `limit` and whether it `meets` it, and the `bolts`, `welds`, and
`edge` that it goes between. A size equal to its limit is within it. `unmet` names the sizes that are not,
and `connections.unmet`, the layouts with some: look at it apart, because `governing` only has strengths.
Distances go from centers of bolts and lines of welds: add half a hole, or a leg, to the limit if your code
counts from there.

**Balance of a node.** Every action of a piece goes alone, and nothing adds those of several pieces.
`balances` does it, to find a force that no piece takes, or a load table that does not close:

```toml
[[analysis.balances]]
id = "truss node"
force = 500
moment = 500
[[analysis.balances.actions]]
id = "wind"
forces = [
  { force = [212132, 212132, 0] },
  { force = [212132, -212132, 0], at = [0.05, 0, 0], moment = [0, 0, 10606.6] },
  { force = [-424264, 0, 0] },
]
```

Write each force as it acts on the node, in the same axes for all, with its point `at` from the node. The
row has the `force` and the `moment` that are left. The `force` and `moment` of the piece are the largest
sizes that you admit, N and N·m; the actions that leave more are in its `unmet`. In a structure, the
analysis already balances its nodes. A force that goes with `sends` always reaches its piece, and
`left_out` says what that one does not take of it.

**End plates with a stiffener or an axial force.** The rows outside the tension flange of `end_plates` can
have a `stiffener`: a plate in line with the web, up to the free edge of the end plate at the height `end`:

```toml
[[analysis.end_plates]]
id = "ribbed plate"
width = 0.229
gage = 0.146
flange = [0.582, 0.602]
outer = 0.673
inner = [0.531]
stiffener = { end = 0.717 }
axis = 0.296
thickness = 0.0286
stress = 310.5e6
actions = [{ id = "wind", moment = 520e3, axial = 125e3 }]
```

The plate folds about the stiffener as it does about the web inside. `beyond` has more rows above `outer`,
from the top one down, as in a connection of eight bolts. With a free edge near the bolts, the strength can
be some 15 % below that of published formulas: the engine finds a pattern of less work, which is the one that
governs. `end_plates` and `column_flanges` also take the
`axial` force of the beam, tension positive, at the height of its `axis`. The beam turns about its pressed
flange, so the demand is `moment + axial × axis`. A tension that can pull both flanges is an error: then
neither is pressed, and each one goes as a T-stub with its own force. With `axis`, the pieces also take the
axial force in `connection_design` and from `sends`.

**Doubler plates.** The `thickness` of a panel can have its doubler plates in it. To know what each plate
takes and check its welds, give them apart; `thickness` is then that of the web alone:

```toml
[[analysis.panels]]
id = "panel"
width = 0.35
height = 0.51
thickness = 0.0133
shear_modulus = 77e9
yield_stress = 186e6
actions = [{ id = "sway", moments = [430e3, 0], column_shear = 95e3 }]
[[analysis.panels.doublers]]
thickness = 0.0127
yield_stress = 186e6
side_weld = { throat = 0.009, strength = 217e6 }
end_weld = { throat = 0.0067, strength = 217e6 }
```

The plate has the strain of the web, so the shear divides by stiffness until one of them yields, and the
others take the rest. The row has the `shear` of each plate and its `flow`, the force per length, which is
the same along the column flanges (`side_weld`) and across them (`end_weld`). The limits are
`doubler_side_weld` and `doubler_end_weld`, with the plate in `index`. With `develop = true`, the welds
resist the yield of the plate and not its part of the action, as some codes ask.

**Forces across a flange.** Each limit of `web_forces` is there only if its data are. In a joint with a
moment, give one piece for each flange of the beam, with `end` when the column stops near it:

```toml
[[analysis.web_forces]]
id = "column at the bottom flange"
[analysis.web_forces.web]
thickness = 0.0125
bearing = 0.035
yielding = { depth = 0.043, slope = 2.5, stress = 345e6 }
crippling = { coefficient = 0.6, slope = 3, offset = 0, exponent = 1.5, flange = 0.0195, depth = 0.36, modulus = 200e9, stress = 345e6 }
buckling = { height = 0.274, coefficient = 21.6, modulus = 200e9, stress = 345e6 }
flange = { strength = 610e3 }
[[analysis.web_forces.actions]]
id = "sway"
force = -950e3
```

The numbers of `slope`, `crippling`, and `coefficient` belong to a code, here only as an example, and have no
default. `buckling` without `coefficient` takes the elastic load of the plate, exact at any distance from
the end, and a `rule` with the curve of the code. `flange.strength` can be that of a `column_flanges`
over the depth between flanges. With `stiffeners`, `stiffener_force` is what passes the least strength of
the web and flange, or `least`; then their contact, shear, welds, and buckling govern.

**Plates with holes and plates that buckle.** What a plate needs besides its yielding goes in the piece
that has its forces:

| Need | Where |
| --- | --- |
| Slotted holes | `slot` in `plates` of a group, or in `holes` of `block_shears` |
| Bolts that hold by friction | `slip` in `bolts` of a group; it goes beside `strength` |
| Metal beside a weld | `base` in `welds`: one entry for each joined part, with the thickness that this line of weld uses |
| A plate that tears with its welds | `weld_ends` in `block_shears` |
| Rupture and buckling at a Whitmore section | `net` and `buckling` in `whitmore_sections`, with the `edges` that hold the plate; then a negative `force` is a push |
| Edges of a gusset, and the webs behind them | `beam_face`, `column_face`, `beam_web`, and `column_web` in `gussets` |
| Shear and axial force of the beam at a gusset | `beam_shear` and `beam_axial` in its actions, and `end_group` |
| Holes and buckling of a shear plate | `net` and `buckling` in its `sections` |
| Members that touch in a splice | `contact` in `splices`; `top_plates` and `bottom_plates` divide the force of a flange |

**Tubes.** `tube_faces` compares the bending of the face, and near the full width other limits govern. Give
them in the same piece: `punching` for the shear of the face around the branch, `branch` for its walls,
which work only in part, and `side_walls` for the webs of the tube, with the fields of `web_forces`.
`chord` lowers the bending of the face with the `chord_stress` of each action. The coefficients of all of
them come from the code. A plate along the tube has a `patch` of width 0. When a shear plate crosses the
tube, `through` divides its force between both faces.

`tube_joints` looks for the yield lines of both branches at once. Codes give that strength as a fit of
tests, which `fit` uses in its place. The `out_of_balance` force bends the chord as a member: check that
in `steelMembers`. `moments` has those of each branch, in the plane of the joint and out of it. What they
use of the face adds to what the forces use, and they also go into `punching` and `walls`. A `fit` has no
moments.

**Branches that overlap.** Give `overlap` in place of `gap`, and the `walls` of both branches:

```toml
[[analysis.tube_joints]]
id = "K"
width = 0.2
thickness = 0.008
stress = 320e6
overlap = { over = 0, length = 0.11, coefficient = 10, ratio = 1.2, full_sides = 0.5, full_width = 0.8, seam = { stresses = [185e6, 185e6], hidden = 2 } }
[[analysis.tube_joints.branches]]
size = [0.14, 0.14]
angle = 0.8
walls = { thickness = 0.005, stress = 320e6, coefficient = 10, ratio = 1.6, full_sides = 0 }
[[analysis.tube_joints.branches]]
size = [0.15, 0.15]
angle = 2.3
walls = { thickness = 0.006, stress = 320e6, coefficient = 10, ratio = 1.33, full_sides = 0 }
[[analysis.tube_joints.actions]]
id = "wind"
forces = [-420e3, 400e3]
```

`branch` compares the walls that work, and `seam` the shear between both branches and the chord. The
results have the `overlap` over the foot of the branch on top, the length of the common `foot`, and what
both branches leave on it: `out_of_balance` and `face_moment`. Give these two to a piece of `tube_faces`
whose `patch` is that foot. A `round` branch has its diameter in both sizes of `size`.

**Round tubes.** A branch loads a round chord at its two sides, and the chord bends there as a ring.
`round_joints` finds the exact plastic strength of that ring under all the branches at one place, wherever
they are `around` the chord, with their forces and their moments out of the plane:

```toml
[[analysis.round_joints]]
id = "cross"
diameter = 0.273
thickness = 0.0125
stress = 320e6
ring = { length = 0.75 }
punching = { stress = 185e6 }
branches = [{ diameter = 0.168, angle = 1.5 }, { diameter = 0.14, angle = 1.2, around = 3.0 }]
[[analysis.round_joints.actions]]
id = "wind"
forces = [-90e3, -60e3]
moments = [[0, 2500], [0, 0]]
```

`fit` takes the place of the ring, or goes beside it, for a K joint, for a moment in the plane of the
branch, and for a branch as wide as its chord. It has a form for each of the three loads and the
`exponents` that join them. Which numbers are mechanics, and which only come from tests:

| Joint | Mechanics | From tests, always in the input |
| --- | --- | --- |
| Moments of the branches | Yield lines, and elastic theory around the branch | Effective widths of `punching` and `walls` |
| Round chord | Ring with hinges, and elastic theory around the branch | `length` of `ring`, or the whole `fit` |
| Overlap | Equilibrium between the branches and the chord | Effective widths, `full_sides`, `full_width`, and `hidden` |

**Hinges away from the column.** The moment of a hinge is `factor`, with all that raises it over the
nominal one, times `stress` and the plastic modulus, less what `cut` takes from both flanges. `actions`
have only the gravity between hinges: the sway comes from the hinges. `with_gravity` and
`against_gravity` are both ends of the beam. With `sends`, their shear and moment at the face go to the
plates, welds, and webs of the joint. Against gravity the sway lifts the beam and pulls its bottom flange:
there both are negative for the pieces that take them.
`column_beams` takes the moments at the axis from the `beams` that it names, by the `id` of the action.

**Components by their geometry.** In `joints`, `part` takes the place of `stiffness` and `strength`: a
`bar` for bolts, plates, and stiffeners, a `tee` for a flange or an end plate that bends with its bolts, a
`panel` zone, or a strip of `web`. `share` is what a code leaves of the stiffness of theory. The piece then
has `components`, with the stiffness and strength of each. `secant = true` gives the `secant_stiffness` of
each action, its moment over its rotation, for a spring in a linear model. With a beam at each side of the
column, `shear_ratio` in an action takes the place of that of the `panel`, as 1 − M₂/M₁, with its sign.

`distribution` says whether a moment goes over a section as `elastic`, the default, on the safe side, or
`plastic`. Every `rule` has the `curve` and `factors` of `steelMembers`.

**All the limits.** With `all_limits = true`, each action also has `limits`: every limit that the engine
compared, with its `demand`, `strength`, `unit` in SI, and `utilization`, which is always demand over
strength. The name of a limit and its `index` stay the same from one run to another. A limit of several
effects at once has unit `1`: its demand is the part of the strength in use, its strength is 1, and its
parts come behind, as `bolt_shear` and `bolt_tension` behind `bolt`, `buckling_normal` and
`buckling_shear` behind `buckling`, or the `plate_branch` of each branch behind the `plate` of a tube
joint. The strength of a part is what the piece resists of it alone; an effect that
alone never reaches the limit, as the shear of a plate with both edges free, has no part. A part does not govern alone, and a
`row` of a joint can use all its strength before the joint does. The limits of a group are in the rows of
that group. An action that nothing balances has `unstable`. In `connection_design`, put it in `pieces`:
each check then gives the worst of each limit in each combination.

**Defaults on the safe side.** `interaction` is the exponent of shear and tension, or of normal and
shear stress; without it, both parts add up. `stiffness` is needed only when the connectors are not
equal. `anchor_width` is needed to compare the bending of a plate with anchors.

**Limits.**

- With `instantaneous_center`, the forces of the bolts are those at the strength of the group, not under
  the action. It takes no tension: use `elastic`.
- A base plate stays flat. A thin plate adds prying: give the `prying` of its anchors. Without `friction`,
  `lugs`, or the `shear` of its anchors, it takes no shear.
- A plate of `doublers` is welded along its four edges, inside the panel. One that goes on above and below
  it without the `end_weld` turns, and its side welds take more. The bending of web and plate because the
  plate is at one side, and the thickness against buckling, are not compared.
- `end_plates` compares only the plate. Its bolts, with prying, go in `tees` or `joints`. Yield lines do not
  say how much of the force goes through a stiffener: its thickness and its welds follow the rule of your
  code.
- Yield lines give the least load of their patterns, and another pattern can be weaker. In `tube_faces`
  the parts of the force and of both moments add up; `punching`, `branch`, and `side_walls` go apart.
- With `lateral`, a splice passes the torsion as two opposite shears of its flanges. That is what
  equilibrium leaves when the web takes none; the bending of the flanges that comes with it in the member,
  warping, is not among its six forces.
- `buckling` compares one plate or strip with its free length; it does not see that of a whole connection,
  nor a gusset that sways.
- `tube_joints` takes two branches on one face. A third one, and moments with an overlap, are not covered.
  The part of a moment out of the plane that twists a slanted branch in the plane of the face,
  `M·cos(angle)`, is not compared.
- `ring` leaves out the axial force in the wall of the chord. It refuses two branches that meet the same
  part of the turn of the chord, as in a K joint: their forces would hide each other. Use `fit`.

Examples: the [basic lists](../crates/engine-api/fixtures/input/valid/connections.json), those for
the [limits of steel joints](../crates/engine-api/fixtures/input/valid/steel-connections.json), and pieces
that [take the forces of others, and more tubes](../crates/engine-api/fixtures/input/valid/steel-connection-paths.json). One more
has the [details](../crates/engine-api/fixtures/input/valid/steel-connection-details.json), such as doubler plates, stiffened end plates, layouts, balances, and reinforcement around anchors. Derivation and
limits: [ENG-CNX-001](../provenance/ENG-CNX-001.md), [ENG-CNX-003](../provenance/ENG-CNX-003.md),
[ENG-CNX-004](../provenance/ENG-CNX-004.md), and [ENG-CNX-005](../provenance/ENG-CNX-005.md).

**Anchors in concrete and shear of a base plate.** These fields of `base_plates` are optional. With
`all_limits`, `limits` has the worst case of each of their limits.

| Field | What it adds | `limit` in `limits` |
| --- | --- | --- |
| `friction` | Shear that the compression resists, by `coefficient`, up to a `stress` over the contact | `friction`, only when nothing else takes shear |
| `lugs` | Flat lugs, each with its `share` of the shear across its face that friction leaves | `lug_bearing`, `lug_bending`, `lug_shear`, `lug_combined`, `lug_breakout`; its welds are in the limits of `group` |
| `anchors[].shear` | The rest of the shear and the moment about z, shared by stiffness | `anchor_shear`, `anchor_combined`; the welds of a washer are in those of `washer_group` |
| `anchors[].shear.bending` | Gap or welded washer: `shear × arm / restraint` | `anchor_bending`, and inside `anchor_combined` |
| `anchors[].prying` | The plate around an anchor as half a T-stub | `prying`; the prying goes into the tension of every other limit |
| `anchorage.tension_breakout` | Cone in tension | `anchor_concrete_breakout_tension` |
| `anchorage.pullout`, `side_blowout`, `bond` | Head or slip, burst side, and glue | `anchor_pullout`, `anchor_side_blowout`, `anchor_bond` |
| `anchorage.shear_breakout`, `pryout` | Edge in front of the anchors, and cone behind them | `anchor_concrete_breakout_shear`, `anchor_pryout` |
| `anchorage.reinforcement` | Bars that take the load in place of the cone or of the edge: see below | `anchor_reinforcement_tension`, `anchor_reinforcement_shear` |
| `anchorage.interaction` | Largest share in tension and in shear at once | `anchor_interaction` |

`pressure`, `plate`, and `anchor` are in the list too. `base_shear` has the shear of friction and of each
lug, and `anchor_forces` the tension, prying, and shear of each anchor.

- The strength of a body of concrete is `single × area / full_area` times the factors of eccentricity,
  edge, splitting, and thickness, and `body` gives all of them, with the `anchors` of the group. The areas are exact for any outline and any
  place of the anchors. Anchors with force whose bodies overlap are one group; the others go apart.
- Every coefficient, exponent, and edge factor is yours. `coefficient` goes with N, m, and Pa in any system
  of units. For a law `k √f h^1.5` in N, mm, and MPa, `coefficient` is `k × 10^1.5`, with
  `strength_exponent = 0.5` and `depth_exponent = 1.5`. `factor` is for all that the engine does not name:
  safety, light concrete, or earthquake.
- `rows` of `shear_breakout` is `each` when every row can break the edge with its own shear and that of the
  anchors in front of it, and `nearest` when the first row takes all the shear.
- Edges in shear are those of every side that the force pushes or runs along; a force along a side counts
  divided by `parallel_factor`.
- The concrete pushes a lug below the plate. That couple changes the pressure and the tensions, and the
  results have it.
- `unstable` also names the actions with shear that nothing takes, as one along the face of the only lug.
- A limit of the concrete without force under an action is not in its `limits`.
- With the method `plastic`, pressure and tensions stay at their strengths: `limits` leaves out `pressure`,
  and `anchor` unless it has `prying`, and `governing` has `plastic`.

**Reinforcement in place of concrete.** Bars that cross the crack can take the whole load of the anchors:

```toml
[analysis.base_plates.anchorage.reinforcement]
tension = { strength = 135e3, grid = { count = [2, 2], spacing = [0.28, 0.48] }, reach = 0.11 }
shear = [{ direction = [1, 0], strength = 40e3, count = 4, offset = 0.05, arm = 0.4 }]
```

- `tension` takes the place of `tension_breakout`, which then only serves `pryout`: give it if you compare
  that one. With the places of the bars, each anchor divides its tension in equal parts among those within
  `reach`, and `strength` is that of one bar. With `strength` alone, each anchor has its own bars.
- Each entry of `shear` takes the part of the shear in its `direction`, for all the anchors with `count`
  bars, or for each anchor with its own ones. The bars at an `offset` below the shear pull more,
  `1 + offset / arm`. Shear in another direction stays in the concrete: `shear_breakout` compares it.
- You give `strength`: the lesser of the yield of a bar and of what its length at each side of the crack
  holds, with every factor; and you choose the `reach` that your code admits.
- The row has `reinforcement`: the force of the `bars` and of each `shear`, the `offset` from the resultant
  of the anchors to that of the bars, and `shear_left`. Put the bars around each anchor: an `offset` makes a
  couple that the engine does not compare. Look at `shear_left` when there is no `shear_breakout`.
- `interaction` counts both in place of the concrete. The struts from the anchors to the bars, and the
  splice of the bars with those of the footing, are not compared.

Not covered: the strength of the bars of `reinforcement` from their size and length, compression in anchors over a gap without
grout, a limit on sustained loads, and groups of several depths. Corners that are not square use the real
area and the distance along the side, which no code defines. The squares of the cones follow the axes of
the plate.

[Example](../crates/engine-api/fixtures/input/valid/base-plate-anchorage.json) with every field.
Derivation and limits: [ENG-ANC-001](../provenance/ENG-ANC-001.md).

**In a structure.** `connection_design`, beside the analysis as `steel_design`, loads the same pieces
with the forces of the results:

```toml
[[connection_design.pieces.base_plates]]
id = "base"
method = "elastic"
plate = { size = [0.5, 0.4], thickness = 0.035 }
modulus = 50e9
strength = 18e6
[[connection_design.checks]]
id = "column A1"
piece = "base"
node = 1
member = 1
strength = ["U1", "U2"]
[options]
allow_experimental = true
```

`pieces` has the lists of `connections`, without `actions`. Many checks can share one piece. Each check
takes the forces that act together in every case or combination of `strength`.

| Field | Meaning |
| --- | --- |
| `member` | The member whose end at `node` loads the piece, at its face when it has rigid arms. Without it, what the structure puts on the support of `node` does |
| `beams`, `columns` | Only for `panels`, in place of `member`: their moments on the joint, and the mean shear of the columns |
| `view` | `face`: z goes from the node into the member, and y is its local y. `side`: x goes from the node into the member, and y is its local y. Only `groups` need it: the other lists have theirs |
| `axes` | x and y of the piece in the local axes of the member, or in the global ones for a reaction, in place of `view` |
| `offset` | From the face to the origin of the piece, in its axes; the forces add their moment |
| `share` | Part of the forces that the piece takes, such as one bolt of four |

`results.connection_design` gives for each check the `governing` limit, with its combination and its
forces; `unstable`, the first state that nothing balances, which `governing` does not count; and
`left_out`, the largest forces that this type of piece does not take, and that need another one. The
detail of those states is in `results.connections`.

- With a spectrum, only the axial force and both moments of a member are known to act together. Each of
  these states comes with both extremes of every shear and of the torsion. In a reaction, all six
  components do. Both are on the safe side.
- With `timeHistory`, name `peak1`, `peak2`…. With second order, the forces are those of the bent
  structure.
- A gusset or a plate takes only the force along its member.
- A splice takes the bending about its weak axis, the shear across the web, and the torsion only with
  `lateral`.
- With `sends` in a splice, the check also covers the pieces that take its forces: `piece` says which one
  governs.
- A base plate takes the shear with `friction`, `lugs`, or the `shear` of its anchors, and the torsion only
  with the last one. What it does not take is in `left_out`.

**Semi-rigid ends.** With `semi_rigid`, a check on a piece of `joints` also gives its stiffness to the
end of the member, and the analysis repeats until both agree:

```toml
[[connection_design.checks]]
id = "beam at 2"
piece = "end plate"
node = 2
member = 7
strength = ["U1", "U2"]
semi_rigid = ["U1", "U2"]
[connection_design.iteration]
tolerance = 1e-6
max_iterations = 50
```

The stiffness is the moment of the joint over its rotation. All the cases share one, the least of those
in `semi_rigid`; to have the exact answer of one combination, name only that one. `semi_rigid` in the
results has the final `stiffness`, the `moment` and `rotation` that set it, and the `change` left. The
warning `API-W-CONNECTION-STIFFNESS` says when the search ended before, or the joint turns more than it
can. A joint needs rows for each direction in which it turns. For another type of piece, give its
stiffness in `spring_i` or `spring_j` of the member.

Two fields of a check count what else turns the joint:

```toml
semi_rigid = ["U1"]
axial = true
opposite = 8
```

- `axial`: the axial force of each case acts on the rows with the moment. Without it, a joint that the
  axial force helps to use up keeps in the analysis a moment that it does not resist, and its
  `utilization` passes 1. The result has the `axial` of the case that set the stiffness.
- `opposite`: the beam at the other side of the column, in the same plane, whose moment shears the same
  `panel`. The engine takes `shear_ratio` = 1 − M₂/M₁ in each state, in place of that of the `panel`, for
  the strength and the stiffness, and gives the one that governs. Both moments are positive when they
  pull the top. Equal moments do not shear the panel. Below zero the other beam turns the panel back:
  that goes off the rotation of this joint, and the panel still has to resist the shear. Each beam has
  its own check, and both can name the other. The panel has to be one of the `components` of a row.

No spring stands for a joint that turns against its moment, or that takes a moment before it turns. With
either field that is an error that names the case, and so is a search that did not end: put the joint in
the model as bars and springs, or leave that case out of `semi_rigid`.

[Example](../crates/engine-api/fixtures/input/valid/connection-design.json), and
[one with semi-rigid ends](../crates/engine-api/fixtures/input/valid/semi-rigid.json), and
[one with two beams at a column](../crates/engine-api/fixtures/input/valid/semi-rigid-node.json). Derivation and limits:
[ENG-CNX-002](../provenance/ENG-CNX-002.md).

### 7.6.3. Nets of cables and bars

`cableNetwork` solves nets of cables and bars in space, with large displacements and small strains,
without a structure: each net has its own `nodes` and `members`. In TOML:

```toml
[analysis]
method = "cableNetwork"
[[analysis.networks]]
id = "mast"
nodes = [
  { id = "foot", position = [0, 0, 0], fixed = ["x", "y", "z"] },
  { id = "head", position = [0, 0, 60] },
  { id = "n", position = [0, 40, 0], fixed = ["x", "y", "z"] },
  { id = "e", position = [36, -22, 0], fixed = ["x", "y", "z"] },
  { id = "w", position = [-34, -20, 0], fixed = ["x", "y", "z"] },
]
members = [
  { id = "shaft", kind = "bar", nodes = ["foot", "head"], ea = 1.5e9, weight = 600 },
  { id = "gn", kind = "cable", nodes = ["n", "head"], ea = 4.2e7, force = 45e3, weight = 21 },
  { id = "ge", kind = "cable", nodes = ["e", "head"], ea = 4.2e7, force = 45e3, weight = 21 },
  { id = "gw", kind = "cable", nodes = ["w", "head"], ea = 4.2e7, force = 45e3, weight = 21 },
]
[[analysis.networks.loads]]
id = "wind"
nodes = [{ node = "head", force = [18e3, 0, 0] }]
[[analysis.networks.cases]]
id = "storm"
weight_factor = 1.2
constant = [{ load = "wind", factor = 1.4 }]
```

**Members.** A `cable` hangs in its exact elastic catenary, taut or slack. A `bar` stays straight and
turns without limit; `acts` leaves it only in `tension` or in `compression`. A `force` keeps its force
whatever its length, as a jack. A cable or a bar has its `unstressed_length`, or the `force` that it has
with its weight in the shape of reference, along its chord. That is a pretension.

**Cases.** The loads are `constant` plus the load factor times `variable`; each one names a load of the
net and its factor. If any member has `weight`, `weight_factor` is required, and 0 leaves it out. A case
also takes `temperature_change` and `settlements` of the supports. Displacements start from the shape of
reference.

**Control.** Without `control` there is one equilibrium, with all the loads.

| `method` | Holds | Passes |
| --- | --- | --- |
| `load` | each of `factors` | nothing: past a limit it goes to another stable shape |
| `displacement` | the displacement of a `node` along an `axis`, at each of `targets` | limits of load |
| `arc_length` | the length of the path in each step | limits of load and of displacement |

`load` does not know by itself that it jumped. With `find_critical`, `passed_critical` tells it for each
factor, at the cost of tens of solutions. `arc_length` gives in `critical` the limit and the bifurcation
points of its path, with the motion that needs no force there. A symmetric structure stays on its
symmetric path past a bifurcation, although it is unstable: `branch_steps` follows the other path to both
sides from the first one. `step` is the norm of the change of all the displacements, so a net with
many nodes needs a longer one. Points give the displacement of `path_nodes`; the last one is complete,
and with `every_state` all of them are.

If no equilibrium is found with smaller steps, the path ends there, `stopped` says why, and the run
warns with `API-W-PATH-STOPPED`.

**Shape.** With `form` the engine finds first where the free nodes go, with loads on the nodes and
without the weight of the members:

- `force_density`: each member gives its `force_density`, force over length. `conditions` impose the
  `length`, the `force`, or the `unstressed_length` of some members, and change the densities as little
  as they can.
- `relaxation`: from the positions given, the members with `force` keep it and the others stretch.

`form` in the results has the positions and the length to cut each member. The cases then start from
that shape.

**Results.** `cable_networks` has the points of each case, and in `members` the greatest tension and
compression of each member, with the case and the load factor where they are. They count every point of a
path, also the unstable ones, but not `branches`. `utilization` compares them with
`tension_resistance` and `compression_resistance`. The engine does not find the buckling of a bar
between its nodes: put it in `compression_resistance`.

[Example](../crates/engine-api/fixtures/input/valid/cable-network.json). Derivation and limits:
[ENG-ELM-013](../provenance/ENG-ELM-013.md).

### 7.6.4. Power lines

`powerLines` hangs conductors over towers and finds their tension and sag in each state of weather. In
TOML:

```toml
[analysis]
method = "powerLines"
conductors = [{ id = "drake", ea = 3.2e7, weight = 15.97, diameter = 0.02814, expansion = 1.89e-5 }]
weathers = [
  { id = "calm", temperature = 15 },
  { id = "hot", temperature = 75 },
  { id = "icy", temperature = -5, ice_thickness = 0.015, ice_weight = 8950, wind_pressure = 350 },
]
[[analysis.lines]]
id = "valley"
conductor = "drake"
towers = [
  { id = "T1", position = [0, 0, 20] },
  { id = "T2", position = [260, 0, 45], string = { length = 2, weight = 900 } },
  { id = "T3", position = [540, 0, 30] },
]
stringing = { weather = "calm", limits = [
  { weather = "calm", tension = 28e3 },
  { weather = "icy", support_tension = 70e3 },
] }
states = [{ id = "hot", weather = "hot" }, { id = "icy", weather = "icy" }]
```

**Towers.** `position` is that of the conductor with its string plumb. A tower with `string` lets it
swing; one without it anchors the conductor, as both ends of the line must. Towers do not move.

**Stringing.** The conductor is strung with the same horizontal `tension` in every span, or as tight as
all the `limits` allow; `governs` names the weather of the one that decides. The limits are met in the
ruling span between two anchored towers, exactly if there is only one. The tensions of `states` are
those that result, and may pass a limit a little in unequal spans.

**States.** The conductor keeps its unstressed length in each span, and the strings lean until every
clamp is in equilibrium. `spans` gives another `weather` to the span that begins at a tower, or says
that it is `broken`: the result is the state at rest, not the jerk of the break. `wind_pressure`
includes the drag and acts across each span; `permanent_strain` is the creep since stringing.

`power_lines` has, for each state, the tension, the sag, and the lowest point of each span, with
`curve_points` points of it, and the force on each tower. `worst_tension`, `worst_sag`, and
`worst_swing` say in which state and where. `utilization` compares the tension at the support with
`strength`. The conductor is one elastic material: its core and its strands are not separated.

[Example](../crates/engine-api/fixtures/input/valid/power-lines.json). Derivation and limits:
[ENG-ELM-013](../provenance/ENG-ELM-013.md).

### 7.6.5. Tanks and pools

`tanks` needs no structure: the model, cases, and combinations must be empty. It takes five lists,
at least one of `walls`, `cells`, `flotation`, and `liquids`, and `elevated`. In TOML:

```toml
[analysis]
method = "tanks"
[[analysis.walls]]
id = "reservoir"
radius = 10.15
height = 6
young = 28e9
poisson = 0.2
thickness = 0.3
base = "hinged"
loads = [{ id = "water", liquid = { unit_weight = 9810 } }]
cases = [{ id = "full", factors = [{ load = "water", factor = 1.4 }] }]
[[analysis.liquids]]
id = "pool"
length = 12
width = 6
depth = 3
density = 1000
method = "housner"
combine = "srss"
motions = [{ id = "x", impulsive = 3, convective = [0.8] }]
freeboard = 0.6
```

**Cylindrical walls.** `tank_walls` gives pressure, displacement, ring force, moments, and shear at
`stations` depths of each case. The largest values are searched along the whole wall and in every
case, so they may be between two stations. With `thickness` the solution is exact; `thicknesses`,
`[depth, thickness]` pairs, is integrated. The base is `free` (it slides), `hinged`, `fixed`, or
`elastic`, against `base_stiffness`. A load is one of `liquid`, `pressures`, and `temperature`, and
it only acts in the cases that name it. Pressures are positive outward: a prestress of P per metre
of height is −P over the radius.

**Cells.** `tank_cells` gives, for each wall between two cells or outside, the largest net force and
moment at the foot in each direction, with the filling that causes it. It does not bend the plates:
load shell elements with these pressures for that.

**Earthquake.** `housner` is his approximation, with one convective mass. `potential` is exact for
small waves in a rigid tank, with `modes` sloshing modes. Prefer `potential` when the depth is more
than 1.5 times the half length or the radius: there Housner puts the impulsive pressure too low.
Accelerations come from the caller, one per mass or by a `spectrum` that the periods read. `combine`
adds the parts by `srss` or `sum`. The pressures do not include the liquid at rest, and the forces do
not include the tank. A wave with `utilization` above 1 passes the `freeboard`; the engine does not
count the pressure on a roof that it hits.

**Elevated.** One of `liquids` and `structure_mass` on a support, as two masses, with the shear and
the moment at the base of the support.

[Example](../crates/engine-api/fixtures/input/valid/tanks.json). Derivation and limits:
[ENG-HYD-001](../provenance/ENG-HYD-001.md).

### 7.6.6. Silos

`silos` gives the pressures of a bulk solid on a bin, by Janssen, and on its hopper, by Walker. It
needs no structure.

```toml
[analysis]
method = "silos"
[[analysis.silos]]
id = "grain"
diameter = 8
height = 24
hopper = { shape = "conical", half_angle = 0.55, outlet = 0.8 }
[[analysis.silos.states]]
id = "fill"
unit_weight = 8000
wall_friction = 0.32
lateral_ratio = 0.5
hopper = { method = "filling", wall_friction = 0.3 }
```

The bin has a `diameter`, two `sides`, or an `area` with its `perimeter`. Give several `states`: a
high `wall_friction` loads the walls most, and a low one the bottom and the hopper. `factors` are
those of discharge, from the caller. Without them the pressures are those of filling, which are
unsafe for the walls of a silo that empties. In the hopper, `filling` and `discharge` find the ratio
between the pressure on the wall and the vertical stress, and `given` takes `wall_ratio`. On a flat
hopper less friction acts than the one given, and the result says how much. `per_length` says that
the forces of a wedge are per metre. Everything is concentric: eccentric discharge needs the rules of
a code.

[Example](../crates/engine-api/fixtures/input/valid/silos.json). Derivation and limits:
[ENG-HYD-001](../provenance/ENG-HYD-001.md).

### 7.6.7. Gravity dams

`gravityDams` compares sections of concrete gravity dams, per metre and without a structure, with
the limits of each combination, and says which one governs.

```toml
[analysis]
method = "gravityDams"
[[analysis.dams]]
id = "D"
profile = [[0, 0], [24, 0], [0, 30]]
unit_weight = 24e3
water_unit_weight = 9810
sections = [{ id = "base", level = 0, friction = 0.8, cohesion = 100e3 }]
loadings = [{ id = "usual", headwater = 28, uplift = "full" }]
[[analysis.dams.combinations]]
id = "usual"
loading = "usual"
factors = { weight = 1, headwater = 1, uplift = 1 }
limits = { sliding = 1.5, overturning = 1.2, compression = 5e6 }
```

**Actions.** x goes downstream and y up, and levels are values of y. A loading may have `headwater`,
`tailwater`, `silt`, `ice`, `uplift`, and `earthquake`; the weight is always there. Each combination
gives a factor to every action of its loading: a missing one is an error, and 0 leaves the action
out. The results list the actions without factors.

**Limits.** `sliding` and `overturning` are the least resistance over demand, and `compression` the
largest principal stress at a face. By default no tension and no crack are allowed. `tension` is
what the section takes before it cracks. `compressed` is the least part of the section that must stay
in compression, so a value below 1 allows a crack. `overturning` compares moments about the
downstream end; the crack and the stresses say more than that ratio.

**Crack.** The section cracks where the tension passes its limit, from either face, and the search
repeats until the uplift in the crack balances. `uplift` says what the water does there: `full`
takes the whole pressure to the tip, and the drains that the crack passes stop working;
`full_to_drains` keeps them; `unchanged` leaves the uplift as it was, for an earthquake. Cohesion
only acts on the part in compression. `unstable` names the combinations that nothing balances; then
`governs` says `equilibrium`, without a utilization.

**Earthquake.** `concrete` and `reservoir` are coefficients, positive downstream. The pressure of the
reservoir is `westergaard` (his series), `westergaard_parabola`, `zangar`, with the `peak` of his
chart, or `inclined_face`, exact for one slope. All of them suppose a rigid dam. For a vertical
earthquake, factor the weight and the water.

[Example](../crates/engine-api/fixtures/input/valid/gravity-dams.json). Derivation and limits:
[ENG-HYD-001](../provenance/ENG-HYD-001.md).

### 7.6.8. Masonry walls and buildings

`masonry` checks masonry without a structure: the model, cases, and combinations must be empty. It
takes one or more of these lists, each independent of the others:

| List | What it gives |
| --- | --- |
| `buildings` | Lateral load shared among the walls of every story, and each wall against its modes of failure. |
| `piers` | Shear that a wall alone resists, by mode. |
| `perforated_walls` | Stiffness of a wall with openings, and the forces of its piers. |
| `infills` | Diagonal strut of an infill, its strength, and what it does to the frame. |
| `arches`, `panels`, `slender_walls` | Pressure or compression that a wall resists out of its plane. |
| `facades` | Share of its weight that overturns a wall, and its curve up to the fall. |

A house of one story, in TOML:

```toml
[options]
allow_experimental = true
[analysis]
method = "masonry"
[[analysis.masonries]]
id = "brick"
unit_weight = 18e3
modulus = 2e9
shear_modulus = 0.8e9
cohesion = 0.2e6
friction = 0.4
tension = 0.15e6
crushing = 2.5e6
factors = { sliding = 0.6, diagonal = 0.7, toe_crushing = 0.8, rocking = 0.9 }
[[analysis.buildings]]
id = "house"
floor = "rigid"
[[analysis.buildings.stories]]
height = 2.5
floor_area = 48
[[analysis.buildings.stories.walls]]
id = "west"
masonry = "brick"
start = [0, 0]
end = [0, 6]
thickness = 0.15
dead_load = 30e3
[[analysis.buildings.stories.walls]]
id = "east"
masonry = "brick"
start = [8, 0]
end = [8, 6]
thickness = 0.15
dead_load = 30e3
openings = [{ from = 1.5, to = 2.7, sill = 0.9, head = 2.1 }]
[[analysis.buildings.stories.walls]]
id = "south"
masonry = "brick"
start = [0, 0]
end = [8, 0]
thickness = 0.15
[[analysis.buildings.cases]]
id = "quake"
dead = 0.9
lateral = [{ force = [0, 35e3], at = [4.4, 3] }]
```

**Masonry.** `masonries` has the materials, and the other lists name them. Each use asks for the
fields that it needs, and for a factor for each mode: write 1 if the strengths are already reduced.

**Buildings.** Stories go from the lowest up, and so does `lateral`, with the load of each floor only.
A `rigid` floor shares it by stiffness, with torsion about the center of stiffness; `at` includes the
eccentricity of the code, so each sign is one case. A `flexible` one works as simple beams between lines
of walls, and spreads the load over `extent` with its resultant at `at`. Between both, run the two: they
are the usual bounds. The stiffness of a wall is that of a cantilever, with bending, shear, and its
openings, unless `stiffness` gives it.

Gravity and moments go down through the walls that continue: the one with the same `id` in the story
above, or those that `carries` names. A wall that no other one carries is an error, unless
`transferred` says that something else takes it. The torsion that opposes the direct shear of a wall is
left out, unless `torsion_helps`.

Each pier is compared with the lateral load in both directions, because a load that lifts one end
presses the other. `utilization` is the shear over the least of the modes: `sliding`, `diagonal`,
`toe_crushing`, and `rocking`. Without it, nothing resists. `governing` says which pier, case, and mode
ask most in each story and in the building, and `density` is the area of the piers over that of the
floor. Gravity alone and bending out of the plane are not compared there: use `slender_walls`.

**Ties and bars.** `reinforcement` adds what the caller decides that ties, horizontal bars, and dowels
give. The engine does not count how vertical bars clamp a joint that slides: put that friction in
`dowels`, or sliding will govern too soon. Its `section` is one of `concrete_design`, as in 7.4: masonry is the concrete of the outline, each
tie a region, the length goes along local y, and the thickness along z. Its bending then takes the place
of `toe_crushing` and `rocking`, with the compression of each case. A wall with openings names the
`pier`, from 0 at its start.

**Infills.** `mainstone` gives a narrow strut and `contact` a wide one: the first lets the frame move
more, and the second attracts more load, so neither is safe for everything. `frame` gives the shear and
moment that the strut adds to the column and the beam at its strength without factors, times
`overstrength`.

**Out of the plane.** An arch needs supports that take its thrust. `best_contact` is an upper bound that
some tests did not reach; `contact` gives the depth. The moments of a panel must last while it turns, and
the bond of plain masonry does not. In a facade, `overturning` is for a wall free at its head, about any
height, and `bending` for one held there.

[Example](../crates/engine-api/fixtures/input/valid/masonry.json). Derivation, tests, and limits:
[ENG-MPO-001](../provenance/ENG-MPO-001.md).

**In a structure.** `masonry_design`, beside the analysis as `concrete_design`, compares the masonry of
the model with its forces:

```toml
[[masonry_design.masonries]]
id = "brick"
cohesion = 0.2e6
friction = 0.4
tension = 0.12e6
crushing = 3.2e6
factors = { sliding = 0.6, diagonal = 0.7, toe_crushing = 0.65, rocking = 0.9 }
[[masonry_design.walls]]
id = "pier A"
masonry = "brick"
group = "pier A"
along = [1, 0, 0]
length = 1.5
thickness = 0.25
strength = ["1.35G", "G+1.5W"]
```

Each of `walls` is one rectangle that takes its forces from one of these:

| Field | Model | Where it is compared |
| --- | --- | --- |
| `member` | A member | Its stations |
| `strip` | Shells, with a strip along the pier or the spandrel | The stations of the strip |
| `group` | Shells or members, with a group and the stories | Both levels of each story, with one result per story. It needs `along` |

The axis of the member or strip has to go through the middle of `length`. Its local y goes along
`length`, or its z with `in_plane = "z"`. `height` is only for `shape_by_ratio` and `out_of_plane`.

- **In the plane**, every place is a section with the axial force, the shear, and the moment that act
  there: `sliding` and `diagonal` compare the shear, `toe_crushing` and `rocking` the moment, and
  `axial` the compression with the factor of `toe_crushing`, or a tension, which plain masonry does not
  resist. With a `section` in `reinforcement`, `flexure` takes the place of the last three.
- **A spandrel** is a wall that lies down: `length` is its height. Give the masonry of that direction,
  and in `tie` the compression that a tie or a lintel can add, N. Without compression, it resists
  nothing.
- **`out_of_plane`** bends the wall between its two ends, with the moments of the analysis there, the
  pressure that balances its shears, and the effect of its deflection. Use forces of first order, or the
  effect counts twice. Without `utilization`, the wall falls.
- **`left_out`** has the largest forces that nothing compares, such as the moment out of the plane of a
  wall without `out_of_plane`.
- With a spectrum, each axial force comes with its own moments, and with the largest shear of both
  extremes. The states of the two ends of a wall that bends out of its plane can come in any pair.
- **`origin`** of a group is `[x, y]` of the middle of `length`. Its moments are about that point, and
  about the centroid of the group without it.

**Confined walls.** `confinement` gives the forces of the concrete ties once the masonry cracks:

```toml
[[masonry_design.walls]]
id = "axis A"
masonry = "brick"
group = "axis A"
along = [1, 0, 0]
origin = [2.5, 0]
length = 5.2
thickness = 0.15
strength = ["G+E", "G-E"]
[masonry_design.walls.confinement]
beam = "bond beam"
ties = [
  { id = "K1", at = -2.5, section = "tie" },
  { id = "K2", at = -0.5, section = "tie" },
  { id = "K3", at = 2.5, section = "tie" },
]
```

`at` goes from the middle of `length` toward `along`, or along the local axis of a member or strip. The
wall goes from one horizontal tie to the next: with one at half the height, give two stories. The
sections are those of `masonry_design.concrete_design`, with local y along the wall in a vertical tie and
up in the horizontal one. They are optional: without them, or without a web or `plain` in `shear.y`, that
force is not compared.

`state` is `uncracked` while the shear stays under the one that cracks the masonry, without factor, and
`cracking` says how close it comes. In `diagonal` some case reaches it, and in `lifted` some case pulls
the whole wall. Then every case of `strength` finds the wall cracked, and each panel is a strut from
corner to corner:

- `tension` of a vertical tie is the one along the story, and `compression` the one at the end where a
  strut lands, with all its vertical part.
- `shear` is the push of the strut on the end of the tie, and `beam_shear` the one on the horizontal tie.
  `push_on_ties` shares the push between them. Without it, each one is given all of it.
- `beam_tension` is for the horizontal ties above and below the panel. One between two stories takes the
  larger of both, not the sum.

These forces start from those of the whole section, so they **replace** the axial force and the shear in
the plane that the analysis gives to the same bars: do not add them. `governing` does not include them.

**A vertical tie of several walls**, at a corner, a T, or a crossing, has the same name in `shared` in each
of them:

```toml
ties = [
  { id = "K1", at = -2, section = "tie", shared = "corner" },
  { id = "K2", at = 2, section = "tie" },
]
```

None of the records of those walls has its whole force. `masonry_design.shared_ties` does, and it
**replaces** their `tension` and `compression`. Each record is for a stretch between two heights, `ends`,
where some of the walls start or end. Give a strip a position at the heights where another wall ends; by
default it has one at every line of nodes.

- In every case and place, `force` is the sum of `walls`, what each wall gives there, and of `bars`.
- A wall gives nothing until it cracks: its own masonry carries its part.
- The engine finds the members of the model that stand in the tie, `members`. Their axial force of the
  analysis, N, is in the cut of each group or strip that has them, and `bars` makes it count once: with `k`
  cracked walls that have the bar, it is `(1 − k) N`. So a bar may be in all the cuts, in one, or in none.
  If no wall cracks, the force is N. A wall shares the force of a bar in its cut among all its ties, so for
  an interior tie the cut that has the bar changes the result.
- `compression` is at one end, with the struts that land on that end.
- The shears stay in the record of each wall, because each strut pushes along its own wall. Two that land
  on the same end have a resultant, but what a section resists at an angle is not statics.

Every wall keeps its moment **out of its plane**. With it the whole corner is in equilibrium, and the tie
does not take it: ask for `out_of_plane`, or look at `left_out`.

With a spectrum the force is combined mode by mode, with the signs that each mode has: it is as exact as any
other force of the analysis. `walls` and `bars` are those that act with `force`, and `seismic` is the part of
the earthquake. Only the push of a tie between the ends of one of its walls, as where a low wall ends, can be
over the real one. Whether each wall cracks is what its own record says, with the largest forces of every case.

`shared_ties_detail = true` in `masonry_design` adds two things. `cases` has the `tension` and `compression` of
each case of `strength`, in its order; one that does not occur is missing. And a shared tie has also a record
where only one of its walls has it, as above the end of a low wall, where the record of the high wall, which
is the largest of its whole height, is too much. With it the engine cuts the walls of a group at the heights
where the others start or end, and not only at its floors, so the forces near there are also closer. Those
cuts can also crack it: `state` in `walls` of the shared tie is then not the one of the record of the wall.

The walls need the same cases in `strength`. Their ties have to be in the same place, within half a
thickness, and with sections of the same axial strength. Nothing but the bars of the tie may be in two cuts.

`struts` says which members stand for the diagonals of each of `infills`. Give them the element
`truss3d.linear`, and the area of the strut: `stiffness_share` is 1 when E·A is that of the diagonal. A
linear analysis also pulls the other diagonal, and `tension` says how much: with two diagonals, give
each one half of the area and join them in `model.struts`, which leaves the whole force in one, or use members
that only push in a nonlinear analysis. `infill_pushes` of `concrete_design` takes what the strut does to the
columns and beams.

[Example](../crates/engine-api/fixtures/input/valid/masonry-design.json): a wall with an opening, made
of shells, two walls of members, and a frame with an infill.
[Another](../crates/engine-api/fixtures/input/valid/masonry-confinement.json): a confined wall of two
stories, of shells with its ties as columns and beams.
[And another](../crates/engine-api/fixtures/input/valid/masonry-shared-ties.json): a corner and a T that
share their ties. [And the last](../crates/engine-api/fixtures/input/valid/masonry-shared-spectrum.json): a
corner with a low wall under a spectrum, case by case. Derivation, tests, and limits:
[ENG-MPO-002](../provenance/ENG-MPO-002.md).

### 7.6.9. Steel members

`steelMembers` takes steel profiles and members with their forces, without a structure: the model,
cases, and combinations must be empty. With `profiles` alone it gives their properties. In TOML,
with invented rules:

```toml
[analysis]
method = "steelMembers"
[[analysis.profiles]]
id = "I300"
shape = { kind = "i_section", height = 0.3, flange_width = 0.15, flange_thickness = 0.0107, web_thickness = 0.0071, fillet = 0.015 }
[[analysis.steels]]
id = "S355"
modulus = 210e9
shear_modulus = 80.77e9
yield_stress = 355e6
[[analysis.rules]]
id = "mine"
tension = { yielding = 0.9 }
shear = { factors = { yield_stress = 1, stiffness = 1, strength = 0.9 }, curve = { kind = "points", points = [[0, 1]] } }
interaction = [{ coefficients = [1, 1, 1], exponents = [1, 1, 1] }]
amplification = 1
effective_width = { internal = { kind = "winter", first = 1, second = 0.2 }, outstand = { kind = "winter", first = 1, second = 0.2 }, near_share = 0.5, stress = "yield" }
[analysis.rules.compression]
factors = { yield_stress = 1, stiffness = 1, strength = 0.9 }
strong = { kind = "perry", imperfection = 0.2, plateau = 0.2 }
weak = { kind = "perry", imperfection = 0.35, plateau = 0.2 }
twist = { kind = "perry", imperfection = 0.35, plateau = 0.2 }
walls = { internal = 1.4, outstand = 0.5 }
[analysis.rules.bending]
factors = { yield_stress = 1, stiffness = 1, strength = 0.9 }
walls = { internal = [[-1, 3.5, 5], [1, 1.1, 1.4]], outstand = [[1, 0.35, 0.9]] }
gradual = false
elastic_share = 1
lateral = { curve = { kind = "perry", imperfection = 0.3, plateau = 0.2 } }
[[analysis.members]]
id = "beam"
profiles = ["I300"]
steel = "S355"
rules = "mine"
length = 6
buckling = { spans = [{ length_factors = { strong = 1, weak = 1, twist = 1 } }] }
[[analysis.members.loads]]
id = "wind"
points = [{ force = [-50e3, 0, 0, 0, 0, 40e3] }]
```

**Axes.** y is the height of a profile and z its width, as the local axes of a member. Results are
about the strong and the weak axis of the section, which in an upright I are z and y. Forces are
`[N, Vy, Vz, T, My, Mz]`, with the signs of `forces_local`; shears act at the shear center.

An inertia has the name of the axis about which the section bends: `iy = ∫z²dA` grows with the width
and `iz = ∫y²dA` with the height, so in an upright I `iz` is the large one. Many tables call z the
vertical axis and give the large one as `Iy` or `Ix`: enter it as `iz`. The same holds for `Iy` and
`Iz` of a section, and for `Asy` and `Asz`, the areas for a shear along y and along z: `Asy`, the one
of the web, goes with `Iz`. If you give the inertias of a table changed over, the engine rejects them.

**Sections without a table.** `steelMembers` needs only `profiles`. With `elastic_shear_areas = true` in
one, `steel_profiles` also gives the areas that deform in shear: `along`, `Asy` and `Asz` of a section,
and `principal`, for a member turned to the principal axes, as an angle. They differ from `shear_areas`,
which resist the shear. The shape `rectangle`, `height` and `width`, is solid: its torsion constant is
exact, so it also serves for concrete and wood. A `profile` in a section of the model takes it too.

**Rules.** The engine knows no code: `rules` has every curve, limit, and factor, and a code only
fills it. `factors` multiply the yield stress, the critical loads, or the strength, so a code can
reduce the material, the member, or both. The slenderness of a wall has no unit: width over
thickness times `√(f_y/E)`. A limit written with another width, such as half a flange to the middle
of the web, takes it from `wall_widths` in the profile; `walls` of `steel_profiles` has the order.
A slender wall needs `effective_width`; without it the member is an error, or with several profiles
that profile does not count.

**Buckling.** `spans` go one after the other along the member, each with its effective lengths.
`moment_factor` and `growth_factors` are 1 unless given, on the safe side. A load above the shear
center makes a beam less stable: give `load_height` with its `height_factor`. With `supports` the
engine solves the whole member with what holds it, its own diagram of moments, and the loads at
`load_point`, and needs none of those factors. The moments of a load are then straight lines between
its points, and each change of slope is a point load: give enough points.

**Checks.** Each force alone, then `interaction` and `section`. `interaction` takes the largest
axial and moment ratios of the span in one load, even if they are in different places, since
buckling depends on all of it. With `amplification`, compression makes the moments grow by
`growth_factor/(1 − N/N_cr)`, at least 1. `section` compares the six forces of each place with the
exact plastic surface of the profile. Where its walls do not let it be plastic, it adds the ratios
to the strengths of the section, on the safe side.

**Choice.** With several `profiles`, `profile` is the lightest one that resists every load. If none
does, it is the heaviest, and `enough` is false.

**In a structure.** `steel_design`, beside the analysis as `concrete_design`, takes the same
`profiles`, `steels`, and `rules`. Each group of `members` has its `strength`, the cases and
combinations to compare, and `buckling` over the length of each member, so `length_factors` serve
members of any length. `results.steel_members` has the worst place of each member and its cause:

```toml
[[steel_design.members]]
members = [1, 2]
profiles = ["I240", "I300", "I400"]
steel = "S355"
rules = "mine"
strength = ["gravity", "lateral"]
buckling = { spans = [{ length_factors = { strong = 1.6, weak = 1, twist = 1 } }] }
```

All the members of a group take the same profile. The analysis keeps the stiffness of the model:
if the chosen profile is another one, change the section and run it again. With `responseSpectrum`,
rows of forces that act together are not mixed, and `supports` take a uniform moment, on the safe
side. With `timeHistory`, name `peak1`, `peak2`…. The methods with second order already bend the
members, so there the rules cannot have `amplification`.

Torsion is uniform: the stresses of restrained warping are not compared. Shear and torsion do not
lower `interaction`; `section` counts them.

Examples: [members alone](../crates/engine-api/fixtures/input/valid/steel-members.json) and
[in a structure](../crates/engine-api/fixtures/input/valid/steel-design.json). Derivation and limits:
[ENG-STL-001](../provenance/ENG-STL-001.md).

### 7.6.10. Slopes, liquefaction, embedded walls, and site response

Four methods of the ground without a structure: the model, cases, and combinations must be empty.
Everything is in SI, per metre where it applies, and nothing is factored. Each one takes several
procedures at once, to compare them. A procedure without a solution does not stop the others: its
record has `reason` instead of a result, and `API-W-GROUND-SOLUTION` says so.

**`slopes`.** Polygons of soil, `[x, y]` with y upward, and `states` with water, surcharges, a
tension crack, and an earthquake. In TOML:

```toml
[analysis]
method = "slopes"
[[analysis.soils]]
id = "clay"
unit_weight = 20e3
cohesion = 3e3
friction_angle = 0.342
[[analysis.slopes]]
id = "cut"
methods = ["bishop", "spencer"]
search = { toe = [22, 40], crest = [45, 65] }
[[analysis.slopes.regions]]
soil = "clay"
outline = [[20, 20], [70, 20], [70, 35], [50, 35], [30, 25], [20, 25]]
[[analysis.slopes.states]]
id = "dry"
```

`fellenius`, `bishop`, `janbu`, `spencer`, and `morgenstern_price` solve every state on the
`surfaces` given, circles or polylines, and on the critical circle of `search`. `refine` and
`refine_vertices` move a polyline to a lower factor. `lowest` has the lowest factor of each method.
Read `doubts` before a factor: it lists the forces that the ground cannot give. Tension at the upper
end of a cohesive slope asks for a `crack`. With `at_limit`, widen the ranges. The factor of `janbu`
is not corrected; `correction` is apart. `critical_acceleration` gives the seismic coefficient that
brings the factor to 1 on that same surface, and with `records` the displacement of Newmark in the
worse of both senses. `infinite_slopes` slide on a plane parallel to the face.

**Earth dams in `slopes`.** One slope takes all the states of a dam. Each state has its water, and may
change the soils and require a factor:

```toml
[[analysis.soils]]
id = "core"
unit_weight = 19e3
saturated_unit_weight = 20e3
cohesion = 5e3
friction_angle = 0.47
consolidated_undrained = { cohesion = 10e3, friction_angle = 0.21 }

[[analysis.slopes.states]]
id = "end_of_construction"
replacements = [{ soil = "core", by = "wet_core" }]    # wet_core has undrained_strength
required_factor = 1.3
[[analysis.slopes.states]]
id = "steady"
water = { line = [[-40, 26], [89.4, 26], [107.8, 3], [213, 0]], unit_weight = 9810 }
required_factor = 1.5
[[analysis.slopes.states]]
id = "drawdown"
water = { line = [[-40, 8], [98, 8], [107.8, 3], [213, 0]], unit_weight = 9810 }
consolidated_in = "steady"
required_factor = 1.2
```

| State | Input |
| --- | --- |
| End of construction | `replacements` with undrained strengths, or with `pore_pressure_ratio` |
| Steady seepage | Its water line, with effective strengths |
| Rapid drawdown | The new water line, and `consolidated_in` with the state before |
| Earthquake, soils that drain | `seismic`, or `critical_acceleration` with `records` for the displacement of Newmark |
| Earthquake, soils that do not drain | The same with `consolidated_in` |

With `consolidated_in` the state goes by the three stages of Duncan, Wright, and Wong (1990). The first
finds the stresses under which the soil consolidated, with the water of the state named and without
earthquake. The second gives undrained strengths to the soils with `consolidated_undrained`. The third
takes the drained strength where it is lower, and its factor is `factor`; `stages` has the other two.
`consolidated_undrained` is the line that touches the circles of **total** stresses at failure of tests
consolidated the same all around, called the R envelope. It is not the line of shear strength
against the consolidation stress: the engine makes that one. Soils without it drain at once. Those
that have it keep the weight of the water that they had.

`states` has the lowest factor of each method in the states with `required_factor`, and
`utilization`, the one required over it. The dam has two faces: give one slope for each, or
`surfaces` on both. Undrained strengths do not fall here with the cycles of an earthquake:
reduce them in a `replacements` soil. The displacement of Newmark is not for soils that liquefy.

**Nails and layers in `slopes`.** Each of `anchors` gives, at the slip surface, the least of three
forces: its `force`, that of the bar; its `bond` beyond the surface, which would pull out; and its
`head_strength` with the bond before the surface, from which the ground would slip off. Without
`head_strength`, the head holds everything. `anchor_forces` writes the force of each one and its
`limit`: `tendon`, `pullout`, or `head`. In a soil nail wall, `bond` has the whole length of the nail,
with the resistance per metre divided by the horizontal spacing, and `action` is `passive`:

```toml
[[analysis.slopes.anchors]]
id = "n1"
head = [0.7, 7]
end = [7.46, 5.19]
force = 100e3
action = "passive"
bond = { length = 7, resistance = 32e3 }
head_strength = 55e3
```

The force of a nail enters whole in one slice, so `spencer` and `morgenstern_price` often have doubts
with strong nails: compare them with `bishop` on circles and `janbu` on polylines.

The bending of the facing and the punching of the head are not calculated: `head_strength` takes the
lower of them, for example from `concreteSections`. In a geogrid that crosses soils or depths with
different bond, `bond.resistance` is one value for its whole length: use the lowest.

**`liquefaction`.** Each layer has one measurement, and each correlation keeps its own factors:
`youd_spt`, `youd_cpt`, `andrus_stokoe`, `boulanger_idriss_spt`, and `boulanger_idriss_cpt`. `ground`
gives the stresses from the unit weights, or the layer brings them. Only a layer whose `state` is
`sand` has a factor. `clay` may still soften, which is not checked. A layer without the measurement
of a correlation is an error, not a layer that resists: mark with `excluded` a soil that cannot
liquefy. The results add the index of Iwasaki and the settlement. The settlement takes the density
of each correlation, so it changes with it.

**`sheetWalls`.** `cantilever`, `cantilever_blum`, `free_earth`, and `fixed_earth` find the least
depth of the toe in each of `states`, with the shear and the moment at equal `stations`.
`passive_factor` is required: with 1 the wall is about to fail. `cantilever_blum` and `fixed_earth`
end at the point where the wall turns: add depth under it. In a clay, `undrained_strength` is that at the
top of the layer and `strength_gradient`, Pa/m, what it grows with the depth, as in `slopes`:
[example](../crates/engine-api/fixtures/input/valid/sheet-walls-clay.json). `staged` is the elastic wall on springs
that yield, excavated by stages with memory. `peaks` has the largest values with their stage. Its
moments and shears go to `concreteSections` to compare them with a section. `bottoms` checks the
heave of clay, `piping` the water that goes up, and `anchors` gives the free length.

**`siteResponse`.** `columns` of soil under several `records`, by the equivalent linear method. The
input gives every curve of modulus and damping, as points `[strain, modulus, damping]`. `place` says
whether the record is on rock at the surface, `outcrop`, or under the soil, `within`. With strains
near 1 %, or in soils that liquefy, do not trust it. Records have up to 16 384 points.

Examples: [slopes](../crates/engine-api/fixtures/input/valid/slopes.json),
[an earth dam](../crates/engine-api/fixtures/input/valid/earth-dam.json),
[nails and geogrids](../crates/engine-api/fixtures/input/valid/reinforced-slopes.json),
[liquefaction](../crates/engine-api/fixtures/input/valid/liquefaction.json),
[sheet walls](../crates/engine-api/fixtures/input/valid/sheet-walls.json), and
[site response](../crates/engine-api/fixtures/input/valid/site-response.json). Derivation, checks,
and limits: [ENG-GEO-018](../provenance/ENG-GEO-018.md),
[ENG-GEO-023](../provenance/ENG-GEO-023.md) for the nails, and
[ENG-GEO-024](../provenance/ENG-GEO-024.md) for the earth dams.

### From tests of the ground to data

`soilTests` takes field and laboratory tests and gives what a calculation needs, without a structure.
Any of its lists is enough: `samples`, `blow_counts`, `cones`, `shear_waves`, `oedometers`, and
`shear_strengths`. In TOML:

```toml
[analysis]
method = "soilTests"
[[analysis.samples]]
id = "clay 4 m"
water_content = 0.30
specific_gravity = 2.7
unit_weight = 18.9e3
assumed = ["specific_gravity"]
sieves = [[4.75e-3, 1.0], [2e-3, 0.99], [0.425e-3, 0.96], [75e-6, 0.88]]
liquid_limit = 0.45
plastic_limit = 0.22
[[analysis.blow_counts]]
id = "N 7 m"
blows = 14.0
energy_ratio = 0.72
rod_length = 8.0
effective_stress = 80e3
overburden = "liao_whitman"
correlations = ["hatanaka_uchida"]
```

**Results.** `soil_tests` has one entry per test, by lists and in their order. Each of its `values` has the
`quantity`, its `value` in SI, and its `origin`: `measured`, `assumed`, `calculated` from the data, `fitted`,
or `estimated`. An estimate also has its `correlation`, the `range` where that one has data, and
`in_range`. Out of range the value is still there: decide before you use it.

**Correlations.** Only those named in `correlations` run, so nothing is filled in silence. One that
lacks a datum is an error that names it. Ask for several and compare them: they scatter widely, and a
local calibration is better. `cone_factor` takes the `Nkt` of the site.

**Samples.** Three of the contents and weights give the rest. `sieves`, with the limits, give the groups of
the unified system and of AASHTO. All are fractions: 45 % is 0.45.

**Penetration.** `energy_ratio` is the fraction of the energy that reaches the rods. `overburden` brings
the blows to 100 kPa. The stresses are given, or come from `ground` and `depth` with the weights in
`grounds`. `liquefaction` and `piles` make their own corrections with the same formulas, so give them the test
as they ask for it: `n60` for `blows` of `liquefaction`, not `n1_60`.

**Laboratory.** Say which readings are on each branch of the oedometer. The `preconsolidation` is where
both lines meet, and is too low in a disturbed sample. A line of strength with a negative cohesion is an error:
ask for `cohesionless`. In Python it is `mamut_engine.soil_tests.run`.

Example: [soil tests](../crates/engine-api/fixtures/input/valid/soil-tests.json). Formulas, sources, and limits:
[ENG-GEO-025](../provenance/ENG-GEO-025.md).

### Structures on their ground

`model.base_springs` puts the six springs of the ground under a rigid footing in a model in space:

```toml
[[base_springs]]
id = 100                       # and 101 to 105: Ux, Uy, Uz, Rx, Ry, and Rz
nodes = [1, 2]                 # the support, and the foot of the column at the same place
width_x = 4.0
width_y = 3.0
depth = 1.0                    # only with firm ground against the sides
shear_modulus = 25e6           # at the strain that the ground will have
poisson = 0.35
density = 1800.0               # with frequency, the stiffness at it; without both, the static one
frequency = 1.6
```

One node goes to the ground; two are for a footing of `foundations`, whose node must be a support. They are
springs like the others, in every method, and the results have them by their ids. A footing turned from X takes
`rotation`, with its axes by rows. The dampers of the ground go in a history or in `harmonic` with `part_damping`,
one for each spring, `{ members = [100], stiffness = dashpot / stiffness }`, with the values of `soilStructure`.

`soilStructure` gives those springs and dashpots by frequency, and what the ground does to a structure of one mass:

```toml
[analysis]
method = "soilStructure"
[[analysis.foundations]]
id = "mat"
width_x = 25.6
width_y = 11.6
depth = 3.0
shear_modulus = 60e6
poisson = 0.33
density = 1800.0
soil_damping = 0.03
frequencies = [0.5, 1.0, 2.0]
[[analysis.foundations.structures]]
id = "tower"
direction = "x"
mass = 4e6
height = 20.0
period = 0.8
damping = 0.05
```

- **`structures`** has the `period` on the ground, its `lengthening` over that of a fixed base, and the `damping` of
  both together. `mass` is that of the mode, and `height` goes up to the center of its forces, about two thirds of a
  building. The ground is taken at the new period.
- **`radiation`** is what the waves take away. It needs deep ground: over rock at a small depth, or for a period longer
  than that of the ground over it, there is much less, and the engine does not know it.
- A code may limit the damping or the drop of the forces: apply its limits to these numbers.

Examples: [method](../crates/engine-api/fixtures/input/valid/soil-structure.json) and
[model](../crates/engine-api/fixtures/input/valid/base-springs.json). Formulas, sources, and limits:
[ENG-GEO-029](../provenance/ENG-GEO-029.md).

### Improved ground

`groundImprovement` takes a wide grid of stone columns, of rigid inclusions, or both apart, without a
structure. In TOML:

```toml
[analysis]
method = "groundImprovement"
[[analysis.stone_columns]]
id = "GC 0.8 at 1.7"
diameter = 0.8
layout = "triangle"
spacing = 1.7
friction_angle = 0.698
modulus = 100e6
unit_weight = 10e3
load = 100e3
bulging = { bearing_factor = 18.0, stress_ratio = 3.0 }
[[analysis.stone_columns.layers]]
thickness = 5.0
modulus = 2e6
unit_weight = 6.5e3
cohesion = 4e3
friction_angle = 0.384
undrained_strength = 16e3
[[analysis.rigid_inclusions]]
id = "RI 0.4 at 2"
diameter = 0.4
layout = "square"
spacing = 2.0
length = 8.0
young_modulus = 1e10
toe_resistance = 3e6
installation = "driven_closed"
load = 60e3
top = "slab"
platform = { thickness = 0.6, modulus = 70e6, pressuremeter_modulus = 25e6, unit_weight = 20e3, friction_angle = 0.663 }
[[analysis.rigid_inclusions.layers]]
thickness = 8.0
modulus = 3e6
pressuremeter_modulus = 2.5e6
shaft_friction = 20e3
ground = "fine"
```

Every `modulus` of a soil or of the stone is the constrained one, the inverse of `mv`.

- **`stone_columns`** gives the settlement of each layer by Priebe: `untreated / factor`. `friction_angle` and
  `cohesion` are those of the column and the soil as one, for `slopes`. `bulging` compares with the undrained strength:
  `load` is the largest pressure on the grid, without a safety factor.
- **`rigid_inclusions`** gives the settlement, the force along the inclusion and the depth of the `neutral_plane`,
  over which the soil hangs from it. Compare `head_stress` with `head_limit`, what the platform can give;
  `largest_force` with `resistance`; and `largest_stress` with the strength of the concrete. The layers go on under
  the toe to the firm ground, whose settlement counts too.

Both take a load much wider than the soft ground is thick. Under a footing they give too much settlement. In
Python it is `mamut_engine.ground_improvement.run`.

Example: [improved ground](../crates/engine-api/fixtures/input/valid/ground-improvement.json). Formulas, sources, and
limits: [ENG-GEO-027](../provenance/ENG-GEO-027.md).

### 7.6.11. Piles and pile caps

`piles` takes single piles and groups under a rigid cap, without a structure: the model, cases, and
combinations must be empty. It has four lists: `soils`, `piles`, `groups`, and `group_loads`. In
TOML:

```toml
[analysis]
method = "piles"
[[analysis.soils]]
id = "clay"
layers = [{ thickness = 20, unit_weight = 18e3, undrained_strength = [40e3, 80e3], tension_ratio = 0.8, alpha = { adhesion = 0.6, bearing_factor = 9 } }]
[[analysis.piles]]
id = "P"
soil = "clay"
length = 12
width = 0.4
perimeter = 1.6
toe_area = 0.16
loads = [{ id = "dead", axial = 300e3 }]
capacities = [{ id = "alpha", shaft = ["alpha"], toe = "alpha", resistance_factors = { shaft = 0.5, toe = 0.5 } }]
[[analysis.groups]]
id = "G"
columns = [{ id = "C", at = [0, 0, 0] }]
heads = [{ id = "h", axial = 200e6, lateral = [{ displacement = 10e6 }], tension = "same", pile = "P", capacity = "alpha" }]
piles = [{ id = "1", head = "h", at = [1, 1, 0] }, { id = "2", head = "h", at = [-1, 1, 0] }, { id = "3", head = "h", at = [0, -1, 0] }]
[[analysis.group_loads]]
group = "G"
loads = [{ id = "dead", forces = [{ force = [0, 0, -600e3] }] }]
```

**Capacity.** Each entry of `capacities` names a method for the shaft, one for every layer or one for
each, and one for the toe. Each layer has the data of its methods:

| Method | Ground | Data of the layer |
|---|---|---|
| `alpha` | Clay, total stresses | `undrained_strength`, `alpha` |
| `beta` | Effective stresses | `beta`; `critical_depth` and `toe_limit` in the capacity |
| `meyerhof` | SPT, sand and silt | `meyerhof`; `displacement` in the capacity |
| `brown` | SPT | `brown`; `installation` in the capacity |
| `eslami_fellenius` | CPT | `eslami_fellenius`; `cone` in the soil and `widths_above` in the capacity |
| `nottingham_schmertmann` | CPT | `nottingham_schmertmann`; `cone` in the soil |
| `none` | Shaft only | |

`tension_ratio` is the friction in tension over that in compression. It has no value by default: a
load that pulls is an error without it. `resistance_factors` are 1 unless given, and only this
comparison uses them.

**Drag force.** `neutral_plane` finds where the ground stops hanging from the pile, from forces alone.
Give permanent loads without factors.

**Settlement.** `settlement` uses t-z curves with the shape of `t_z` in each layer and the friction of
one capacity, and a q-z curve at the toe. After the last point of a curve the resistance stays. With
`ground`, the settlement of the ground by depth, it finds the drag force too. Ground that hangs from the pile pulls
it down with the friction in tension, so every layer needs its `tension_ratio`.

**Lateral load.** `lateral` uses the p-y curves of the layers: `matlock` for soft clay, `reese` for
sand, both static, or your own `points`. The axial load acts on the deflection. The section is
elastic: lower `inertia` for cracked concrete. `broms` is a check by hand for uniform ground.

**Buckling.** `buckling` gives the axial load that buckles a pile that stands out of the ground or crosses very soft
soil, its `effective_length` and its `slenderness`:

```toml
[analysis.piles.buckling]
head = "fixed"
held = false
ground_displacement = 0.02
```

The ground counts with the secant stiffness of its p-y curves at `ground_displacement`: try a larger one and see how
little the load changes. `held` is for a head that cannot move sideways. The load has no safety factor and is that
of a perfect pile. The moments of `lateral`, and those of a group with the curves of its piles, already have the axial
load on the deflection: compare the section with those, and do not magnify them again. With no lateral load, add one, or
a moment, for the pile that is not straight.
[Example](../crates/engine-api/fixtures/input/valid/pile-buckling.json); formulas: [ENG-GEO-028](../provenance/ENG-GEO-028.md).

**Groups.** The cap is rigid and its axes are x and y in plan and z up. A `head` has the stiffness of
the piles that share it. `axial` and `lateral` are numbers; what is missing comes from the curves of
`pile`, and the group iterates until the forces of the curves balance the load. If they never do, the load has
`failure`: the piles move without end. Then `axial_factor`
and `p_multipliers` say how much the other piles weaken it: they are required, and 1 means nothing.
`tension` is required too: `same`, `none`, or `separates`. Plane 1 of a pile goes along its
`azimuth`, and plane 2 across it.

`group_loads` has the loads that act together, at the columns. `piles` of the result has the largest
compression, tension, shear, and moment of each pile, each with the load that governs.

**Cap.** `sections` gives moment, shear, and axial force of whole vertical sections, `punching`, the
force inside a perimeter around a column or a pile, and `struts`, the struts and ties of caps of two,
three, or four piles. The vertical reactions of `struts` include the weight of the cap, as if it came
down the column, which is on the safe side.

**Concrete.** `concrete` in a group compares its loads with sections of `concrete_design`, a list of
materials and sections beside `groups` as that of a structure:

```toml
[analysis.groups.concrete]
strength = ["dead", "wind"]
service = ["dead"]
piles = [{ head = "h", section = "pile" }]
cuts = [{ cut = "x", section = "cap", shear_distance = 0.4 }]
ties = { area = 1.2e-3, strength = 315e6, anchorage = { available = 0.45, needed = 0.6 } }
struts = { strut_stress = 12e6, pile_stress = 14e6, column_stress = 18e6, tie_height = 0.15 }
[[analysis.groups.concrete.punching]]
column = "C"
punching = { corners = "square", moment_shares = [0.4, 0.4], perimeters = [{ distance = 0.4, depth = 0.8, strength = 1.2e6 }] }
```

| Key | What it compares |
|---|---|
| `piles` | The section of the piles of a head: axial force, both moments, shear, and torsion. Its y goes along plane 1 of the pile, and its z along plane 2 |
| `cuts` | A section of the cap, per metre. The y of the strip goes along the cut, and its z up. `shear_distance` moves where the shear is compared toward the `normal` |
| `punching` | Perimeters around a `column` or a `pile` with a `shape`, less what the piles and the weight take inside |
| `ties` | The largest tension of `struts` against `area` times `strength`. With `anchorage`, also against the part of it that the length beyond the node of the pile, `available` over `needed`, holds |
| `struts` | The compression of each strut at its pile and at the column, and the pressure of the piles and of the column, against the stresses that are given |

At a pile, a strut has the area that the pile and `tie_height`, the height of concrete that the ties
grip, show in its direction. At the column, it has its part of the column by load; with moments, only the
part of the column centered on the resultant presses. Without `demand` in the results, the resultant is out
of the column. `strut_stress` rejects the cases of a spectrum, whose reactions do not act together.

With the curves of a pile, its section is compared all along it; with stiffnesses from numbers, only at
the head, because nothing is known of the moment below. The shaft takes the axial force little by
little, so below the head the section is compared with that of the head and with none. The moments of
`cuts` are the mean over the whole width of the cap. The slenderness of a pile that stands out of the
ground does not count here. The results are in `concrete` of each group, and a load that nothing holds
is in its `unstable`, not among the largest values.

**Block.** `block.capacity` is that of the piles and the ground between them, in clay, and
`block.settlement`, the consolidation under an equivalent footing.

**When a load does not stand.** Its record has `failure` with the reason, and the other loads go on. It
is not among the largest values, so look for `failure` before using them. Without a resistance there
is no `utilization`.

Depths in the results of a single pile are from the ground surface. The moments of a pile are positive
as that of a positive lateral force above its head.

[Example](../crates/engine-api/fixtures/input/valid/piles.json). Derivation, sources, and limits:
[ENG-GEO-017](../provenance/ENG-GEO-017.md).

### 7.6.12. Vibration, wind, moving loads, and steps

Five methods make a structure vibrate, linear unless `timeHistory` has `nonlinear`. All are `Experimental`: they need
`allow_experimental`. The damping is `damping`, one ratio for every mode, `mode_damping`, one per
mode, or `rayleigh`. The modes that are not requested follow the loads statically, except in
`footfall`. `static_loads` are cases, such as gravity, that act at the same time.

| Method | What acts | Cases in the results |
| --- | --- | --- |
| `timeHistory` | Ground motions, cases times functions of time, and an initial motion | `maximum`, `minimum`, `peak1`… |
| `harmonic` | Cases or the ground following a cosine, at many frequencies | `maximum`, `minimum`, `peak1`, `opposite1`… |
| `randomVibration` | Spectral densities, or gusts of wind | `rms`, `maximum`, `minimum` |
| `movingLoads` | Trains of forces along a line of members | `ID:maximum`, `ID:minimum`, `ID:CONTROL:maximum`… |
| `footfall` | Harmonics of walking | None |

**What acts together.** `maximum`, `minimum`, and `rms` have the extreme of each value, at different
instants: use them for drifts and envelopes. The values of `peakN`, `oppositeN`, and the cases of a
control act together, and those are the ones for `concrete_design` and `foundations`.
`randomVibration` and `footfall` have none, so they accept neither block.

**What a displacement is made of.** With ground motions from rest and one `damping` ratio, each node of
`history_nodes` has `parts`, to follow its displacement by hand: `constant`, that of `static_loads`, plus the
sum over the motions of `modes` times `D(t)`, minus `rest` times the acceleration of the ground. `D` is the
displacement of an oscillator with the period of the mode, and `rest` stands for the modes left out.

**Forces in time.** A blast on the case `push`, let go from a deformed position:

```toml
[analysis]
method = "timeHistory"
mode_count = 6
mass_kind = "lumped"
damping = 0.02
time_step = 0.01
steps = 500
history_nodes = [15]
functions = [{ id = "blast", points = [[0, 1], [0.05, 0]] }]
forces = [{ case = "push", function = "blast", factor = 3, delay = 0.2 }]
initial = { released = [{ case = "push", factor = 0.5 }] }
```

The functions are straight between their points and are integrated exactly, also when their points do
not fall on a step. `initial_energy` says which part of the initial motion the modes have: if it is
far from 1, request more. With `direct` there are no modes: the whole matrices are integrated, with
`dampers` between nodes and `part_damping` in some members. `substeps` divides the step; about 20 in
the period of a mode give 1 % of error in it. `energy` shows the balance.

**Earthquakes that cause damage.** With `nonlinear`, and `direct`, the fiber members, hinges, nonlinear
springs, `reinforced` shells, and beds that lift do their work at every instant, from the equilibrium with
`static_loads`:

```toml
[analysis]
method = "timeHistory"
mass_kind = "lumped"
time_step = 0.01
mode_count = 3                   # damping of the first modes at rest
damping = 0.03
rayleigh = { mass = 0.2 }        # adds to it, in the whole structure
direct = { rule = "hht_alpha", alpha = -0.05, substeps = 2 }
motions = [{ direction = [1, 0, 0], accelerations = [0, 0.8, -1.7, 2.9] }]
static_loads = [{ case = "G", factor = 1 }]
history_nodes = [23]
nonlinear = { tolerance = 1e-8, max_iterations = 25, dampers = [
  { id = "d1", node = 2, other_node = 13, direction = [0, 5, 3], coefficient = 6e4, exponent = 0.4 }] }
```

- A step without equilibrium in `max_iterations` is halved, up to ten times. If that is not enough, the
  response ends there: `time_history.stopped` and `API-W-HISTORY-STOPPED` say why, and what came before is
  valid. It may be a collapse, or a law that breaks at once.
- Rayleigh damping takes the stiffness at rest. With `stiffness`, a part that has yielded keeps the damping
  of the elastic one, which adds a force that it can no longer resist. Prefer the damping of modes, that
  proportional to the mass, or `elastic_part`.
- `elastic_part = true` in a `part_damping` of `direct` leaves the plastic rotation of the hinges out of the
  velocity of their bars. The damping works between the hinges: each one feels its moment besides that of the
  bar, and both together never pass its strength. `moment` and `usage` of the hinge include it; the
  `end_forces_local` of the member do not. It is for bars that are elastic between their hinges, not for fibers.
  For the same damping as `rayleigh`, leave its `stiffness` out and give it here:
  `part_damping = [{ members = [11, 12], stiffness = 0.002, elastic_part = true }]`.
- `damping_state` says which modes `mode_count` takes: `rest`, those of the structure without loads, or
  `after_static_loads`, with the stiffness that it has in equilibrium with `static_loads`: P-Delta, pendulums
  that carry the building, ground that has lifted. With either of them `periods` and `damping_ratios` of
  `time_history` have them. Without it they are those at rest, and the results do not say them.
- `rotation = true` in a damper, here, in `direct`, and in `harmonic`, makes it work with the rotations of its
  nodes about `direction`, such as the ground under a footing that rocks: `coefficient` in N·m·s/rad, and its
  `forces` are moments, N·m, with `rotation` true beside them.
- A damper of `nonlinear` pulls with `coefficient · v^exponent`, in N·(s/m)^exponent.
- `second_order` is that of `pushover`, with shells too. `initial` is not supported. Heat in
  `static_loads` stays, and in `forces` it changes in time with the function.
- `histories` writes what the hinges, the isolators, and the stories do in time, in
  `time_history.histories`, with the values and signs that they have in a case:

  ```toml
  [analysis.nonlinear]
  tolerance = 1e-8
  max_iterations = 25
  rotation_limit = 0.1
  histories = { every = 5, hinges = [{ member = 11, end = "i" }], isolators = [301], stories = true }
  energy_groups = [{ id = "soil", members = [310, 311], dampers = ["s1"] }]
  ```

  One of each `every` instants is written, and always the last one: the time is `index` times `time_step`.
  `first_turn` of each hinge is the first instant where it has turned, written or not, so it says in which
  order they start; it is missing if the hinge never turns.
  A drift is that of the vertical line where its size is greatest, with its sign. What does not fit in
  250 000 rows is rejected before the analysis, with the number of rows in `data`.
- `energy_groups` counts apart the energy of some members, springs, isolators, shells, and dampers: `work` is
  that of its elements, part of the second number of `energy`, and `damped` that of its dampers and
  `part_damping`, part of the third. What is left of both is of the parts without a group; the damping of
  `rayleigh` and of the modes is always there. `hinge_energy` is the plastic work of every hinge. It is already
  in the `work` of the group of its member: **do not put members with hinges in a group if you also subtract
  `hinge_energy`**, or it is subtracted twice. In the step where a hinge starts to turn, its moment is the mean
  of both ends of the step, as in `energy`, so the sum is a little less than the strength by the rotation.
- `rotation_limit`, in rad, ends the response at the last instant where no node, member, or side of a shell
  turns more, and `stopped` names what does. The analysis supposes small rotations, and without this limit it
  goes on after the building has fallen. At 0.1 rad they ignore 0.5 % of the height. Springs and isolators do
  not count. **A plastic hinge can turn more than the limit**: between a node and a member that turn in
  opposite senses, up to twice. Look at its `plastic_rotation` too.
- In `energy`, the second number is the work of the elements, stored or spent. Double `substeps` until the
  drifts stop changing: equilibrium in each step does not mean that the step is short enough.

Measurements are in [ENG-ANL-017](../provenance/ENG-ANL-017.md). Example:
[floor with hinges and a damper](../crates/engine-api/fixtures/input/valid/nonlinear-history.json), and
[what happens in it in time](../crates/engine-api/fixtures/input/valid/nonlinear-history-states.json), and
[with heat and every damping](../crates/engine-api/fixtures/input/valid/nonlinear-history-damping.json).

**Isolated buildings.** `model.isolators` holds the building on rubber, rubber with lead, or friction
pendulums, in `nonlinearStatic`, `pushover`, and `timeHistory` with `nonlinear`:

```toml
[[isolators]]
id = 301
nodes = [1]                      # from the ground, or [lower, upper]
kind = "lead_rubber"
vertical_stiffness = 4e8
tension_stiffness = 4e7          # that of compression unless given
stiffness = 3e5                  # after yielding
initial_stiffness = 3e6
strength = 9e3                   # force of a wide cycle at zero displacement

[[isolators]]
id = 303
nodes = [3]
kind = "friction_pendulum"
vertical_stiffness = 8e8
radius = 1.5
friction = 0.06
initial_stiffness = 2e7          # before sliding
moment_at_bottom = 1             # the dish is below
```

- `rubber` takes only `stiffness`. Both horizontal directions work together, and a pendulum lifts instead
  of pulling.
- The weight on the displaced isolator bends the ends without `second_order`. `moment_at_bottom` is the
  part of that moment that the lower end takes, 0.5 unless given.
- Each member of the results that is an isolator has `isolator`: `displacement`, `force`, `axial_force`,
  and `elongation`.
- Friction does not change with the speed, the pressure, or the heat. Run the analysis with the lowest
  and the highest properties.
- Avoid `stiffness` in `rayleigh`, and damping in the modes that move the isolators: both take their
  stiffness at rest, which is high, and add damping that does not exist.
- A linear analysis rejects isolators; use springs with their effective stiffness there.
- `ritz_tolerance = 0.02` in `nonlinear` is the fast nonlinear analysis: the structure moves as a sum of a
  few shapes: what the loads, the motions, and the forces of the isolators, nonlinear springs, and
  dampers do statically, and then the slowest modes. Only those can be nonlinear then. The engine adds
  shapes until displacements, absolute accelerations, and base shear change by less than the tolerance.
  `ritz_error` in `time_history` has the last change of each, against `reference` shapes, and
  `ritz_vectors` the number of shapes used.
- `ritz_vectors = 90`, instead, fixes that number. The results are those of 90 shapes, and `ritz_error` is
  their error, measured against more. An error of the engine gives the least number, **which is not enough**.
- `API-W-RITZ-VECTORS` warns if the error is above `ritz_tolerance`, or above 5 % with `ritz_vectors`, and if
  `settled` is false: the greatest number of shapes that it tries, some 400, is not enough to measure it.
  `ritz_error` is an estimate and not a bound, and it does not look at the forces of each member. With
  every shape it is the direct integration. It saves time with many `substeps` in structures with rigid
  floors; without them it needs hundreds of shapes, and the direct integration is usually faster.

Derivation and checks are in [ENG-ANL-018](../provenance/ENG-ANL-018.md). Example:
[building on three kinds of isolators](../crates/engine-api/fixtures/input/valid/isolated-building.json).

**Machines.** `harmonic` gives amplitude and phase at each of `frequencies`. For a rotor, put a unit
force in a case and give `unbalance`, its mass by eccentricity; a force that turns is two loads with
phases a quarter of a cycle apart. Near a resonance, the frequencies must be closer than the damping
ratio times its frequency, or the peak is lost. `loss_factor` is hysteretic damping.

**Wind and noise.** `randomVibration` takes `sources`, each with the points of its one-sided spectral
density, or `gusts`: for each part of the building, the case of its mean wind, its position, its mean
speed, and the spectrum of its turbulence. `decay` has the coefficients of the exponential coherence.
The spectra and coefficients come from the caller. The mean wind is already in the results. Each
value has its own peak factor of Davenport for `duration`. `acceleration_weight` weighs the
accelerations for comfort. There is no vortex shedding or aerodynamic damping.

**Trains.** `movingLoads` places a unit force at positions of `line` at most `spacing` apart. A
twentieth of the span gives an error of about 0.4 % in the deflection between them. A crossing
without `speed` is static; one with it needs `dynamic`. Each of `controls`, a force of a member or a
displacement, gets its influence line and two complete cases per crossing. The forces do not depend
on the vibration: the vehicle has no mass or suspension.

**Steps.** `footfall` needs a case with the weight of the person where they walk, the `harmonics` of
the guide that applies, and `paces`, in steps per second. It gives the steady acceleration at
`history_nodes`, and with `walk`, the one from rest with its greatest running RMS. The walk starts at
once, so give the harmonics as sines, with a phase of −π/2, or it starts with a blow. `impulse` is for
floors of high frequency: the effective impulse of one step for the frequency of each mode, which does
not depend on the size of the weight. `worst` is the greatest RMS. Only the modes requested move.

Without a model, `mamut_engine.vibration` in Python and `engine_analysis::dynamics` in Rust have the
response spectrum of a record, floor spectra, measures of comfort, rainflow counting, and Miner's sum.

Examples: [forces in time](../crates/engine-api/fixtures/input/valid/time-forces.json),
[harmonic](../crates/engine-api/fixtures/input/valid/harmonic.json),
[gusts](../crates/engine-api/fixtures/input/valid/random-vibration.json),
[trains](../crates/engine-api/fixtures/input/valid/moving-loads.json), and
[steps](../crates/engine-api/fixtures/input/valid/footfall.json). Derivation and limits:
[ENG-ANL-015](../provenance/ENG-ANL-015.md).

### 7.6.13. Mat foundations and slabs on the ground

`model.shell_beds` rests walls and slabs on elastic ground in every analysis that takes shells. It is
data of the model, not a method:

```toml
[[shell_beds]]
  id = "raft"
  shells = [201, 202, 203, 204]
  modulus = 30e6                 # of subgrade reaction, pressure over settlement, N/m³
  friction = 6e6                 # shear stress over sliding, N/m³
  shear_stiffness = 15e6         # second parameter of Pasternak and Vlasov, N/m
  beyond = true                  # the ground goes on outside the border

  [[shell_beds.node_moduli]]     # stiffer at a corner
    node = 1
    modulus = 45e6
```

`ground` of each case has the pressure at every node, `max` and `min` with their nodes, and the force of
the ground on the shells. With the reactions it balances the loads. The dead load of the example, rounded and
with one node of its twenty:

```json
{"id": "raft", "force": [0, 0, 1615475], "max": {"node": 8, "pressure": 70455},
 "min": {"node": 20, "pressure": 37131}, "pressures": [{"node": 8, "pressure": 70455}]}
```

- The ground pushes and pulls, so the response is linear. A negative `min` is ground that would have to
  pull: the slab lifts there and the results are not valid for that case. `API-W-GROUND-TENSION` says
  so, with the worst node and combination. With combinations, it does not look at the cases alone, which
  are only their parts; in methods of vibration, it looks only when they have `static_loads`, and in
  `movingLoads` never. For a slab that lifts, use `compression_only` with a modulus, or `raft`, below,
  with ground in layers and several combinations.
- Without `friction`, supports or walls must hold the slab in its plane; without them the analysis says
  that the structure is unstable.
- A constant modulus gives an even pressure under an even load, whatever the thickness. Real ground is
  stiffer at the borders. `node_moduli` or `shear_stiffness` with `beyond` represent it.
- With `beyond`, the ground outside holds the border and the corners. It needs free ground for a few times
  √(G/k): it does not serve for a narrow gap between two slabs, a small opening, or an axis of symmetry
  where the model stops.
- With `shear_stiffness` the pressure is k w − G ∇²w inside and k w at the nodes of the border. The border
  also has a force along its line, which is only in `force`.
- In an envelope of a spectrum the pressures are the combined ones, without sign; `seismic_combinations`
  adds and subtracts them from the static loads.
- With `compression_only = true` the ground does not pull, and the shells come off it wherever that is,
  also inside each one. It needs `nonlinearStatic`, whose one case must have all the loads that act
  together, already with their factors, and one step is enough:

  ```toml
  [analysis]
    method = "nonlinearStatic"
    case = "0.9D+W"
    load_factors = [1]
    tolerance = 1e-9             # of the unbalanced force, over force_scale
    force_scale = 1e6            # N, of the order of the loads
    max_iterations = 50
  ```

  `ground` then has `contact`, the part of the area that presses. From Rust and Python,
  `static_nonlinear`. It has no `shear_stiffness`: where the slab lifts, the surface of that ground moves
  apart from it. `friction` acts on the whole base, also where it lifts. If the loads leave the base, the
  analysis says that the structure is unstable or does not converge.
- `pushover` and `timeHistory` with `nonlinear` take these beds too, also with `second_order`.

Derivations: [ENG-ELM-015](../provenance/ENG-ELM-015.md). Examples:
[raft with four columns](../crates/engine-api/fixtures/input/valid/shell-raft.json) and
[slab that lifts](../crates/engine-api/fixtures/input/valid/slab-uplift.json).

### 7.6.14. Shells of layers, with ribs, or of known stiffness

A shell takes `section` instead of `thickness` and `law`. It serves for cross-laminated timber, ribbed and
waffle slabs, composite decks, and orthotropic plates, in every analysis that takes shells:

```toml
[[shells]]
  id = 10
  nodes = [1, 2, 7, 6]
  section = "clt"
  axis = [1, 0, 0]               # local x: the direction 1 of a layer at angle 0

[[shell_materials]]
  id = "timber"
  modulus = 11e9
  modulus_across = 0.37e9
  poisson = 0.35
  shear_modulus = 0.69e9
  transverse_shear = [0.69e9, 0.05e9]   # G13 and the rolling shear G23
  density = 450
  expansion = [5e-6, 35e-6]

[[shell_sections]]
  id = "clt"

  [[shell_sections.layers]]      # from the -z face to the +z one
    material = "timber"
    thickness = 0.04
  [[shell_sections.layers]]
    material = "timber"
    thickness = 0.03
    angle = 1.5707963267948966
  [[shell_sections.layers]]
    material = "timber"
    thickness = 0.05
```

Instead of `layers`, `ribbed` has a solid `slab`, `ribs_x`, `ribs_y`, and a `deck`; `stiffness` has the
matrices A, B, D, and of shear. The shear stiffness of layers and ribs comes out of their equilibrium, so it
needs no correction factor.

- Resultants are about the plane of the nodes. In a section that is not symmetric about it, membrane forces
  and moments are coupled: a slab with ribs that bends without membrane force has Nx = 0, not zero strain.
- There is no slip between layers, nor between slab and deck. A connection that slips makes the section less
  stiff than this.
- Ribs are spread over their spacing. The bending of the slab from rib to rib is not in the results, and near a
  concentrated load the ribs next to it take more.
- Concrete ribs and slabs are not cracked. Give the cracked stiffness with `stiffness` or lower moduli.
- The weight acts at the plane of the nodes. A wall whose section is off it has a moment that is not counted.
- `concrete_design.slabs` takes those with `ribbed` and rejects the others. The stresses of each layer are not in
  the results.

Derivations: [ENG-ELM-015](../provenance/ENG-ELM-015.md). Example:
[timber, ribs, and deck](../crates/engine-api/fixtures/input/valid/shell-sections.json).

### 7.6.15. Walls and slabs up to damage

A section with `reinforced` is concrete that cracks and crushes, centered on the nodes, with layers of
bars that yield. It runs in `nonlinearStatic`, `pushover`, and `timeHistory` with `nonlinear`, in shells of four nodes:

```json
{"id": "wall", "reinforced": {"thickness": 0.2, "strips": 2, "crushing_length": 1.0,
  "concrete": {"fc": 2.8e7, "ec0": 0.002, "fcu": 5.6e6, "ecu": 0.006, "ft": 1.5e6, "fracture_energy": 120},
  "bars": [{"law": "steel", "area": 8e-4, "z": 0},
           {"law": "steel", "area": 1.2e-3, "z": -0.07, "angle": 1.5708}]}}
```

Each strip of the thickness is in plane stress, so axial force, shear in the plane, and bending act
together. The cracks turn with the principal strains. `area` is per width, `z` the height over the nodes,
and `angle` goes from local x. `ecu` is the strain where the concrete has crushed over
`crushing_length`, and `fracture_energy` opens a crack: with them the damage does not depend on the
size of the elements. An element so large that a crack would release more energy than it takes is an
error that says how small it must be.

Each shell of the results has `strains`: the principal ones of the concrete and those of each layer.
Give the steel some hardening (`b` above 0): a wall whose bars are perfectly plastic has directions
without stiffness, and the curve stops there. Near the base, use elements no larger than a quarter of
the length of the wall: with a third, its strength is about 7 % high.

`second_order`, in the same three methods, makes the membrane forces of every shell act on its deformed
shape: elastic, layered, ribbed, or `reinforced`, of three or four nodes. Each iteration takes the forces
that it finds, not those of gravity, and reactions, stories, strips, and energy include the effect. It is
P-Delta with moderate rotations, not large ones: a wall that leans gets shorter, as members do, but
curvatures and loads stay those of the initial shape. The deflection between two nodes only counts through
them, so a wall needs several shells between floors: with 6 along a cantilever, its critical load is 1 % off
in bending out of its plane, and with 12, 0.3 %. A load that the structure cannot hold is an error in
`nonlinearStatic`, and ends the curve or the response in the other two.

The concrete has no Poisson effect; its strength does not fall with cracks across it, nor grow with
confinement; and unloading goes to the origin, so cycles take less energy than in a test. Transverse shear is
elastic: the shear of a slab is checked apart, and so is punching.

Where cracks open one after another there is no equilibrium until the last one, and the force drops at once. A
step of `pushover` or `timeHistory` may then take eight times `max_iterations`; `nonlinearStatic` never
passes it, so near the strength give it some hundred, or use `pushover`. A long step can jump over a crack,
so compare the curve with that of half the `step`. It converges: in a wall 6 m tall, points where cracks
were opening were up to 5 % off with 0.4 mm, and nothing changed from 0.1 mm down; the greatest force was
within 0.1 % with any of them. Under a motion that keeps a wall at its strength, compare two values of
`substeps`: with 10 ms the greatest shear was 2 % low.

For punching, give `concrete_design.slabs` its `columns` with `punching`, as in a linear analysis. The
engine looks at every point of the curve of `pushover`, every instant that `timeHistory` with `nonlinear`
gives, and every step of `nonlinearStatic`, with the shear and the moments that act together there, whatever
`strength` names. `path` of each perimeter has its `worst` point and `first_exceeded`, the first one above
the resistance, with its control displacement or time and the point before, in `previous`: the excess
starts between both, so use a small `step`. `API-W-PUNCHING` names the first column. **The analysis keeps the
connection as it was, so from `first_exceeded` on its results are not valid**: a slab that punches drops its
moment and its shear, and its load goes to the other columns. Measurements are in
[ENG-ANL-016](../provenance/ENG-ANL-016.md) and, for the shells, in
[ENG-ELM-018](../provenance/ENG-ELM-018.md) and [ENG-MAT-005](../provenance/ENG-MAT-005.md). Example:
[wall pushed both ways](../crates/engine-api/fixtures/input/valid/pushover-wall.json).

### Piles under a structure

`foundations.piles` puts groups of piles under supports. `soils`, `piles`, and `groups` are those of
the `piles` method; instead of `group_loads`, each group has one entry in `group_supports`:

```toml
[[foundations.piles.group_supports]]
group = "left"
columns = [{ node = 1 }]
loads = ["dead", "lateral"]
```

The opposite of the reactions of the node, with its three forces and three moments, acts at the `at`
of the column, in each case or combination of `loads`. The name of the case is that of the load, also
in `block.settlement.loads`. `along` is the direction of the x axis of the group, `[1, 0, 0]` unless
given. With several columns, each entry has its `column`, and the nodes must be as far from each other
as the columns. `weight_factors` multiplies the weight of the cap, as that of the footings. The node
needs a support in Uz, and cannot have a footing too.

The results are the `piles` and `pile_groups` of the `piles` method.

**Spectra.** The extremes of a spectrum do not act together. Under one column, a group takes every
combination of the extremes of its six reactions: with heads whose stiffnesses are numbers the forces
are linear, and none is larger between the extremes. Those cases are not in `loads` of the result, only
in the largest values. It is an error, and not a guess, to ask for a spectrum with stiffness from the
curves of a pile, with `struts`, with several columns, or when a head that is not `tension = "same"`
pulls at some extreme.

The `concrete` of a group works here too, with `foundations.piles.concrete_design`. With a spectrum,
`service` is an error, and so is a section of a pile or of the cap whose `factors` change with the
strain: between the extremes it could be worse.

The group does not change the stiffness of the supports of the model.

[Example](../crates/engine-api/fixtures/input/valid/pile-foundations.json). Derivation and limits:
[ENG-GEO-017](../provenance/ENG-GEO-017.md).

### Ground under a footing: two layers, pull, springs, and flexibility

Four more things that `foundations` gives of its footings, each one only if asked for:

```toml
[foundations.soils.bearing.lower]   # of the last of [[foundations.soils]]
  thickness = 2.0                   # of the upper ground, below the base
  cohesion = 45e3
  friction_angle = 0
  unit_weight = 17e3
  punching = { coefficient = 0, adhesion = 65e3 }

[[foundations.pullouts]]
  footing = "leg"
  strength = ["storm"]
  cover = [{ thickness = 1.5, unit_weight = 17e3, friction = [0, 20e3] }]
  foundation = 30e3                 # its weight less that of the ground in its place
  cone_angle = 0.35
  vertical_shear = true
  resistance_factor = 0.5

[[foundations.base_springs]]
  footing = "leg"
  shear_modulus = 9e6
  poisson = 0.4
```

- **`lower`** is another ground under that of `bearing`. For a weaker one, `punching` takes a block with
  vertical sides through the upper ground, with the coefficient and the adhesion that you read from the
  charts of Meyerhof and Hanna, and `projected_area = true` spreads the load 2 to 1. For a stronger one,
  `failure_depth` is how deep the failure would go in the upper ground alone. The methods hold only for
  vertical loads: with a horizontal force in a case of `strength` the analysis stops with an error,
  so a retaining wall, which shares this data, cannot use it.
- **`pullouts`** compares a column that pulls, as the leg of a tower, with the ground over its footing:
  the weight of a cone, a prism with friction on its sides, and the ground that the base pushes from
  below. The least one governs. `pullout` of the footing has one entry for each. The cone alone has been
  unsafe in tests of towers, so ask for the others too. `weight_factors` do not change it.
- **`base_springs`** gives in `springs` of the footing the six static springs of an elastic half space.
  It only reports them: `model.base_springs` puts the same ones in the model, see
  [structures on their ground](#structures-on-their-ground).
- **`settlement.flexibility = true`** gives in `flexibility`, by case, how much the center of the footing
  settles for each unit of vertical force on each footing. Use it to share loads between a structure and
  layers of ground. Do not add the vertical spring of `base_springs`: it is the same settlement.

[Example](../crates/engine-api/fixtures/input/valid/tower-foundations.json). Derivation, sources, and
limits: [ENG-GEO-017](../provenance/ENG-GEO-017.md), [ENG-GEO-012](../provenance/ENG-GEO-012.md), and
[ENG-GEO-009](../provenance/ENG-GEO-009.md).

### Slabs that lift from layered ground

`raft` rests some slabs of the model on layers of ground, instead of on a modulus of subgrade reaction.
Every point settles with the pressures of the whole base, so the borders and the center differ without
choosing moduli by zones, and the ground only pushes:

```toml
[analysis]
  method = "raft"
  shells = [1, 2, 3, 4]          # rectangles of four nodes, at one level and turned the same
  friction = 5e6                 # shear stress over sliding, N/m³
  overburden = 20e3              # effective stress at the base before building, Pa

  [[analysis.layers]]            # from the base down
    thickness = 3
    modulus = 15e6
    poisson = 0.35
    unit_weight = 9e3            # effective
    consolidation = { volume_compressibility = 4e-8 }
  [[analysis.layers]]
    thickness = 7
    modulus = 60e6
    poisson = 0.3
    unit_weight = 10e3

[options]
  allow_experimental = true
```

From Rust it is `Structure::raft`, and from Python, `Structure.raft`. `raft` of each combination says
what the ground does. That of the example with wind, rounded and with one shell of its twelve:

```json
{"force": [-200000, 0, 1737979], "contact": 0.75, "iterations": 1,
 "max_pressure": {"shell": 4, "pressure": 194970}, "max_settlement": {"shell": 8, "settlement": 0.0287},
 "shells": [{"id": 1, "pressure": 0, "settlement": -0.0069, "gap": 0.0081, "modulus": 0}]}
```

- Each combination is solved on its own, with its loads already multiplied. `cases` is empty, and adding
  results of two combinations has no meaning.
- `contact` is the part of the base that presses the ground. Below 1 the slab lifts, and `gap` says how
  much in each shell. It is an error when the loads leave the base and nothing holds it.
- Each shell presses evenly, so the mesh says how fine the pressures are. A stiff slab has very high
  pressures at its border: a rigid square of n by n equal shells settles about 0.22/n of itself too much.
  Narrower shells at the border halve that.
- The shells must be rectangles with their sides in the same two directions. The error names the shell and
  the side that is not. The rest of the model has no such limit, and `shell_beds` can hold other shells.
- `modulus` is pressure over settlement: the modulus of subgrade reaction that gives the same. It is
  another one in each combination, and can be huge or negative where a shell hardly settles.
- `friction` acts on the whole base, also where it lifts. Without it, supports must hold the structure in
  its plane.
- Layers with `consolidation.indices` depend on the pressure, need `overburden`, and take several steps in
  each combination, so they are much slower. The pressures are those on top of `overburden`.
- The most is 5000 shells. The time and the memory grow with their square.

Derivations: [ENG-ELM-015](../provenance/ENG-ELM-015.md). Example:
[slab with wind](../crates/engine-api/fixtures/input/valid/raft.json).

### Construction by stages, creep, and tendons

`stagedConstruction` follows a structure while it is built and while it ages. In each stage, parts and
supports appear or go, loads start to act, supports settle, and tendons are stressed. Between two stages
time passes: concrete creeps and shrinks, and steel relaxes. A beam of two spans, the second one built on
the first and prestressed, in TOML:

```toml
[analysis]
  method = "stagedConstruction"
  member_parts = 4                 # divides each member inside; a tendon needs it

  [[analysis.stages]]
    id = "span 1"
    time = 0
    age = 5                        # of the new parts, in the unit of time
    add = [1, 2, 4]                # members, springs, and shells
    add_supports = ["prop"]
    loads = [{ case = "weight", only_new = true }]
  [[analysis.stages]]
    id = "stress"
    time = 3
    tendons = ["first"]
    remove = [4]
    remove_supports = ["prop"]
  [[analysis.stages]]
    id = "long term"
    time = 10000

  [[analysis.materials]]           # your curves; the engine names no code
    id = "c40"
    parts = [1, 2]
    modulus = { exponential = { rate = 0.08, reference = 28, power = 0.5 } }
    creep = { terms = [{ factor = 4, age_shift = 0.1, age_power = 0.2, delay = 500, exponent = 0.3 }] }
    shrinkage = { growth = { final = -3.5e-4, start = 3, delay = 100 } }

  [[analysis.tendons]]
    id = "first"
    members = [1, 2]
    start = [0, 0]                 # [y, z] from the axis, m
    pieces = [{ to = 4, offset = [-0.2, 0], joint = 0 }, { to = 10, offset = [0.15, 0], joint = 0.8 }]
    area = 8e-4
    modulus = 195e9
    friction = 0.19                # per rad
    wobble = 0.001                 # per m
    jacking = [{ end = "start", force = 1.1e6, slip = 0.005 }]

  [[analysis.combinations]]
    id = "U"
    stage = "long term"
    factor = 1.2
    loads = [{ case = "live", factor = 1.6 }]
    primary = false

[options]
  allow_experimental = true
```

From Rust it is `Structure::staged_construction`, and from Python, `Structure.staged_construction`.

- **`cases`** are the accumulated state after each stage, by its `id`. With `changes`, each stage of
  `staged` also has what it changed. `combinations` are those of the options: the combinations of the model
  must be empty, because a load needs to know on which structure it acts. `concrete_design`,
  `steel_design`, and `foundations` use both names.
- **A new part has no stress** where its nodes are when it appears. `position = "design"`, by default,
  levels each floor when it is built; `"deformed"` prolongs the structure as it is. It changes the
  displacements and, without `second_order`, not the forces.
- **What goes** leaves its forces on the rest. A support holds from the start unless some stage adds it.
- **Creep** adds the effect of every past change of stress, in `steps` between two stages, 20 by default.
  With `ageing_coefficient` each interval is one step with the age-adjusted effective modulus: faster,
  and as good as that coefficient. The creep coefficient refers to the `E` of the law. It is linear: it
  is unsafe for concrete under high stress, from about half of its strength.
- **Tendons** follow the strain of the structure, so elastic shortening of later stages, creep, and
  shrinkage take their force away without more data; `relaxation` adds that of the steel. `force` gives one
  force instead of `jacking`, and `pretensioned` loses some of it in the transfer. `staged` has the forces
  of each chord in each stage. Tendons of one stage are stressed at once.
- A member with a tendon gives the forces **of its section without the tendon**: `-P` and `-P e` are in
  them. In a combination with `primary = false` they are out, and what is left of prestress are the
  secondary moments. Use it when the section of the design has the tendon as steel, with `tendons`.
- `factor` multiplies the loads and their creep, and `prestress_factor`, all that the tendons did.
- **`second_order = true`** makes the axial forces accumulated at each moment act on the displaced
  structure, with what creep adds to it, in members and shells. Use it for slender columns under
  permanent load: see below.
- Members and shells must be linear. A part with creep cannot have a bed of its own: hold it with springs.

**Second order by stages.** What to know about `second_order`:

- The displacement that counts is the whole one of the nodes, also what they had moved before a part
  appeared. A column built with `position = "design"` on a floor that has moved is straight from there to
  its place in the drawings, so its load acts out of plumb. With `"deformed"` it prolongs the slope.
- An initial imperfection is given in the coordinates of the nodes, or as a small lateral load.
- `member_parts` is 2 by default instead of 1, so that a member can buckle between its nodes. A beam
  that turns over sideways may need more: see below.
- Members in space also **turn over sideways** (lateral-torsional buckling), and give the weak moment and
  the torsion of the turned beam. For steel profiles give the section a `profile` and the member a
  `load_point`: see "Steel profiles that warp and turn over", below. Without them a member has neither
  warping nor asymmetry, and its loads act on its axis: the critical moment of an I with equal flanges is
  0.4 to 0.95 of the real one between 3 and 12 m, but that of a T or of a load on the top flange can be
  **unsafe**, by a third to two thirds, and the torsional buckling of thin crosses and angles is not seen.
  With solid and closed sections nothing of this matters.
- `pDelta`, `pDeltaCombinations`, and `buckling` count only axial forces, so they do not see a beam turn over.
- A spring between two nodes that are apart counts as a strut or tie with hinges at its ends. A spring to
  the ground, or without length, adds nothing. To see the side reaction of its foot, restrain there the
  three translations by name: `fixed` only holds those that the parts of the node use.
- A tendon does not bend more the part that holds it, bonded or not: it moves with the section, and its
  tension straightens as much as its compression bends. The column buckles under its outer load alone. A
  cable outside the section that only touches the structure at its ends must be a bar, not a tendon.
- If the structure buckles, the run ends with `ENG-E-0006` and says the stage, or the combination, and the
  time. Between the critical load of the long term, with the modulus `E / (1 + creep)`, and that of the
  instant, the deflection grows with time and there is no error, because each time has its equilibrium:
  the warning `API-W-LONG-TERM-BUCKLING` says what part of the axial forces the structure can hold. It
  looks at the stages from the last one that adds or removes parts or supports. With a material that ages,
  it warns early: a little over that load the deflection still stops.
- Rotations are small. `API-W-LARGE-ROTATION` warns when a node, or the line between the ends of a member
  or spring, turns more than 0.1 rad: up to 80 % of the critical load, that is an error of 1 % in the
  sideways displacements, and 0.23 rad, of 5 %. At 95 % of it the same errors come with 0.06 and 0.14 rad.
- Results do not add up. A combination with `factor` and `prestress_factor` equal to 1 adds its loads to
  the stage as it is. With others, the construction runs again with every load, settlement, and shrinkage
  by `factor`, and the tendons with the force that they had by `prestress_factor`. Each different pair of
  factors costs one more run.
- Near the critical load the steps matter more: a column that creep bends seven times more has an error of
  3 % with 20 `steps` and of 0.1 % with 320.
- `slenderness` of `concrete_design` and `amplification` of `steel_design` are rejected with it, because the
  analysis already bends the members. Without `second_order` both are accepted. If there are tendons, their
  names must then be combinations with `primary = false`, whose axial force is that of the outer loads.

**Steel profiles that warp and turn over.** The section takes the same `profile` as `shape` in
`steel_design`, and gives the member its area, inertias, torsion, warping, shear center, and asymmetry. In
TOML:

```toml
[sections.beam.profile]
kind = "i_section"
height = 0.3                       # along local y
flange_width = 0.15                # along local z
flange_thickness = 0.0107
web_thickness = 0.0071

[[members]]
id = 1
from = 1
to = 2
section = "beam"
law = "steel"
orientation = [0, -1, 0]           # local z level, so local y goes up in a member along X
load_point = [0.15, 0]             # [y, z] from the centroid, m: the top flange
```

From Rust it is `Structure::profile_section` and `MemberOptions::load_point`, and from Python,
`Structure.profile_section` and `load_point` of `Structure.member`.

- A number beside `profile`, such as `Iz` of a table, replaces its own. Without a profile, give `Iw`, m⁶,
  the shear center `ys` and `zs` from the centroid, m, and `beta_y` = ∫y(y²+z²)dA/Iz − 2`ys` and `beta_z` =
  ∫z(y²+z²)dA/Iy − 2`zs`, m, about the principal axes, beside `A`, `J`, `Iy`, and `Iz`. `steelMembers` has all
  of them in `steel_profiles`. The profile of an angle has turned principal axes: the error gives its values
  about them and the angle for `orientation`.
- `load_point` moves the loads of the span and those of `area_loads`, not the own weight, which stays at the
  centroid, nor what is given on a node. If the load does not go through the shear center, as in a channel, it
  twists the member in every method. `load_point` here starts at the centroid, and that of `steel_design` uses
  the coordinates of the shape. A load that hangs or sits on a hinge or rail follows the section, as here;
  a slab that also holds the flange sideways is a support, and it is not in the data.
- The ends of a member **warp freely**, which is the safe side. A continuous beam or a welded end holds more:
  a cantilever with its warping held resists 1.4 to 2 times more with an I of 300 mm between 8 and 3 m.
- The critical load comes out a little high, on the unsafe side, against the exact bar: with two axes of
  symmetry, up to 3 % with 2 `member_parts` and 0.5 % with 4; with one axis or none, up to 13 % and 2 %, and
  under 1 % with 8. `API-W-LATERAL-PARTS` says when to give more.
- `linearStatic`, `modal`, the spectra, and the histories without `nonlinear` use the warping, the shear center,
  and the loads at their point. So do `pDelta` and `buckling`, which also see a column buckle by torsion or by
  torsion and bending, but not a beam turn over, nor the height of its loads. The `second_order` of
  `nonlinearStatic`, `pushover`, and `timeHistory`, hinges, fibers, Winkler beams, trusses, and D2 cannot use
  the data, and the error names the member.

`shortening` compares columns. With `stage`, a `reference`, and the `nodes` of each column from the lowest
up, `staged.columns` says how much each level goes down after it is built, `after`, how much `raised` it
must be built to end in its place, and how much `longer` the column under it must be.

Examples: [bridge of two spans](../crates/engine-api/fixtures/input/valid/staged-construction.json) and
[slender column with second order](../crates/engine-api/fixtures/input/valid/staged-second-order.json).
Derivations and limits: [ENG-ANL-019](../provenance/ENG-ANL-019.md),
[ENG-ANL-020](../provenance/ENG-ANL-020.md), and [ENG-ANL-021](../provenance/ENG-ANL-021.md).

### Prestressed and composite sections

The sections of `concreteSections` and `concrete_design` can have more than concrete and bars:

| Field | What it adds |
|---|---|
| `bars[].stress` | Tendons. It is their stress when the section has no strain, Pa. `bonded = false` keeps it, or `strength_stress` in strength. |
| `profiles` | Structural steel, all inside the outline or all outside: encased profiles, beams under a slab, and tubes. |
| `additions` | Concrete that started to work at another time, outside the outline, such as a slab on a precast beam. |
| `construction` | Stages of the section, which give the strain that each part has of its own. |

A prestressed beam that receives its slab, in TOML:

```toml
[[analysis.sections]]
  id = "precast"
  concrete = "beam"
  shape = { kind = "polygon", points = [[-0.4, -0.2], [0.4, -0.2], [0.4, 0.2], [-0.4, 0.2]] }

  [[analysis.sections.bars]]
    id = "strands"
    steel = "strand"
    area = 1.4e-4
    stress = 1.35e9                # before the transfer, because it is pretensioned
    pretensioned = true
    layout = { kind = "points", points = [[-0.35, -0.12], [-0.35, 0], [-0.35, 0.12]] }
  [[analysis.sections.additions]]
    id = "topping"
    concrete = "slab"
    shape = { kind = "polygon", points = [[0.4, -0.7], [0.55, -0.7], [0.55, 0.9], [0.4, 0.9]] }

  [[analysis.sections.construction]]
    id = "transfer"
    add = ["section", "strands"]   # `section` is the outline
    force = [0, 0, 120e3]
  [[analysis.sections.construction]]
    id = "wet slab"
    force = [0, 0, 140e3]          # besides the earlier one
    [[analysis.sections.construction.interval]]
      part = "section"
      creep = 0.8                  # strain of creep over the elastic one, in this interval
      ageing = 0.85
      shrinkage = -1.5e-4
  [[analysis.sections.construction]]
    id = "composite"
    add = ["topping"]
```

`construction` of each section gives the stresses of every part after each stage. The checks start from
the last one, and **their forces are the total ones**, with those of the stages. `creep`, `shrinkage`,
`ageing`, and `relaxation` of each interval come from the caller, and each material needs its
`service_modulus`.

- Without `construction`, give `initial` to a profile or addition when you know it: its strain at the
  origin, κy, and κz when the outline has no strain.
- `strength` counts the strain of its own of each part. `factors` and `steel_limit` measure the strain of
  the section, without what a tendon had before.
- `profiles` of a service demand has the least and greatest stress of each profile. Crack widths count only
  what a tendon gains since the concrete around it had no strain.
- A curve of `kind = "block"` depends on one neutral axis, so it cannot have `additions`.
- Tendons without bond, in a real member, gain some stress at failure: without `strength_stress` it is on
  the safe side while the tendon is in the stretched part.

Example: [three sections](../crates/engine-api/fixtures/input/valid/composite-sections.json). Derivation
and limits: [ENG-SEC-012](../provenance/ENG-SEC-012.md).

**In a structure.** `concrete_design` takes the forces of `stagedConstruction` with the names of its stages
and combinations, in any section, also with `profiles`. To count the tendons of the analysis as steel of
the section, name them in the check and use combinations with `primary = false`:

```toml
[[analysis.combinations]]
  id = "U"
  stage = "long term"
  factor = 1.2
  loads = [{ case = "live", factor = 1.6 }]
  primary = false                  # leaves the secondary moments of prestress

[[concrete_design.members]]
  members = [1, 2]                 # or `strips`, for a slab
  section = "t"
  strength = ["U"]
  tendons = [{ id = "cable", steel = "strand" }]
```

- Each station has every tendon where it crosses it, with the force of its stage: all the losses are in it.
  `tendons` of `strength` says where, and its stress if the section had no strain, which already leaves out
  the elastic shortening. `tendon_stress` is the largest one in service.
- The slope of a tendon takes its share of the shear and torsion before the webs are compared.
- `prestress_factor` multiplies that stress too. A tendon without bond keeps the stress of its stage, or
  `strength_stress` in strength.
- The section has no `options`, `construction`, `initial`, or `stress` of its own, and its materials need
  `service_modulus`: that of the concrete at the age of the stage, because creep is already in the force. It
  needs some bar or profile besides the tendons.
- Name every tendon that crosses the members: with `primary = false`, one that is left out neither loads
  nor resists. The full force counts from the anchorage: a pretensioned one needs its transfer length, so
  leave the ends out with `range`.
- **Slabs.** Use `strips` as wide as the part that shares the tendons. `slabs`, point by point, takes the
  tendons as loads whatever `primary` says: its bars resist what the balance leaves, without the
  compression nor what the tendons still can take, which is on the safe side.
- Deflections, capacity shears, and joints of `concrete_design` do not use sections with `tendons`. The
  displacements of the stages already have the prestress and the creep.

Example: [beam of two spans](../crates/engine-api/fixtures/input/valid/prestressed-design.json).

### Composite beams and columns

**Strength.** A section with `profiles` is composite. A beam under a slab, in TOML:

```toml
[[analysis.sections]]
  id = "floor"
  concrete = "slab"
  shape = { kind = "polygon", points = [[0.4, -1.2], [0.52, -1.2], [0.52, 1.2], [0.4, 1.2]] }
  strength = { crushing = 0.0035, demands = [{ id = "midspan", force = [0, 0, 600e3] }] }

  [[analysis.sections.profiles]]
    id = "beam"
    steel = "structural"
    shape = { kind = "polygon", points = [[0, -0.1], [0.015, -0.1], [0.015, -0.005], [0.385, -0.005], [0.385, -0.1], [0.4, -0.1], [0.4, 0.1], [0.385, 0.1], [0.385, 0.005], [0.015, 0.005], [0.015, 0.1], [0, 0.1]] }
    connection = 1.32e6            # N that the connectors pass at most; without it, all that is needed
```

- A profile inside the outline takes the place of its concrete: an encased column, a filled tube whose
  outline is the filling, or a wall with steel at its ends. They resist N, My, and Mz together.
- `connection` is for strength only. It is the resistance of the ductile connectors between the section and
  the nearest place without moment; `compositeBeams` gives it as `connection`.
- For slender columns use `slenderness` in `concrete_design`.

**Local buckling of the steel.** A thin wall of a profile buckles before it yields. Name in `local_buckling`
those that can, with the curve of your code:

```toml
    [analysis.sections.profiles.local_buckling]
      poisson = 0.3
      [[analysis.sections.profiles.local_buckling.walls]]
        id = "web"
        kind = "flat"
        from = [0.385, 0]            # middle line of the clear part, [y, z]
        to = [0.015, 0]
        thickness = 0.01
        edges = ["simple", "simple"] # `free`, `simple`, or `clamped`, at each end
        near_share = 0.4             # of what works, how much stays beside the most compressed end
        curve = { kind = "winter", first = 1, second = 0.2 }   # illustrative values
```

- `against_concrete = true` is for a wall that touches concrete, which can only buckle away from it: those of
  a filled tube, the flange under a slab, or those of a profile with concrete between its flanges. The
  coefficient is then higher: 5.32 instead of 4 between simple supports, and 9.98 instead of 6.97 between
  clamped ones.
- `kind = "round"` is a round tube, with `center`, `radius`, and `thickness`. The critical stress is that of a
  perfect tube: its curve must have what imperfections take away, which is much.
- The engine finds the critical stress of every wall from its own stresses in each position of the neutral
  axis, and takes away the strip that buckles. This counts in the strength with N, My, and Mz, with partial
  `connection`, in `concreteSections` and in `concrete_design`.
- `wall` in `resisted` is the one that loses most, with its stress, critical stress, and `share` that works.
- Service counts the walls whole. `wall` of a demand, and `wall_stress` of a member, say which one is nearest
  to its critical stress: with `share` under 1 it buckles with those forces, and the state is not valid.
- The hinges of capacity design take the profile whole, because a stronger hinge loads its surroundings more.
- A wall that you do not name does not buckle.

Example: [filled tubes, a beam, and a profile with concrete between its flanges](../crates/engine-api/fixtures/input/valid/slender-steel-sections.json).
Derivation: [ENG-SEC-015](../provenance/ENG-SEC-015.md).

**Deflection and slip.** `compositeBeams` needs no structure. Its two parts are elastic and bend together
while their joint slips:

```toml
[analysis]
  method = "compositeBeams"

[[analysis.beams]]
  id = "floor"
  length = 12
  upper = { modulus = 31e9, area = 0.3, inertia = 4.225e-4, centroid = 0.465, faces = [0.4, 0.53] }
  lower = { modulus = 210e9, area = 8.45e-3, inertia = 2.313e-4, centroid = 0.2, faces = [0, 0.4] }
  supports = [{ at = 0 }, { at = 12 }]

  [[analysis.beams.connectors]]
    stiffness = 300e6              # N/m²: force per slip of each one over their spacing
    strength = 330e3               # N/m that they keep while they slip more
  [[analysis.beams.loads]]
    id = "wet slab"
    lower_only = true              # the steel alone
    uniform = [{ force = -10e3 }]
  [[analysis.beams.loads]]
    id = "live"
    uniform = [{ force = -14e3 }]
    points = [{ at = 3.5, force = -60e3 }]
  [[analysis.beams.loads]]
    id = "shrinkage"
    strain = -3e-4
```

Each load has its `stations`: deflection, moment, forces and stresses of both parts, slip, and
`connection`: what the connectors resist from there to the nearest section without moment, on the side
where they resist less. A side that ends in a clamped support does not limit, because the support holds
the parts. `connectors` has the force per length of each stretch along it, with its largest one and
`utilization`, which is 1 where they yield. `stiffness` has the two limits, without connection and with a
rigid one. Loads start from zero: add their results only while no connector yields, and use a lower `modulus` of the slab for
long-term loads.

Example: [two beams](../crates/engine-api/fixtures/input/valid/composite-beams.json). Derivations and
limits: [ENG-SEC-013](../provenance/ENG-SEC-013.md) and [ENG-SEC-014](../provenance/ENG-SEC-014.md).

### Dams, massive concrete, and ground by finite elements

`solids` divides a body into finite elements and solves up to three problems on the same mesh, without a
structure: the model, cases, and combinations must be empty.

| Block | What it gives |
|---|---|
| `seepage` | Heads, pore pressures, discharges, and the free surface of steady flow. |
| `heat` | Temperatures, steady or in time, with the heat of hydration. |
| `stress` | Displacements, reactions, and stresses in stages, and the safety factor by strength reduction. |

Write only the ones that you need. A dam that leaks and its stresses, in TOML:

```toml
[options]
allow_experimental = true
[analysis]
method = "solids"
[analysis.mesh]
domain = "plane_strain"
blocks = [{ id = "dam", shape = "quad4", material = "fill", corners = [[0, 0], [6, 0], [6, 10], [0, 10]], divisions = [12, 20] }]
places = [
  { id = "base", line = [[0, 0], [6, 0]] },
  { id = "upstream", line = [[0, 0], [0, 8]] },
  { id = "downstream", line = [[6, 0], [6, 10]] },
]
[analysis.seepage]
materials = [{ id = "fill", conductivity = 1e-5 }]
water_unit_weight = 9810
flows = [{ id = "full", free_surface = true, heads = [{ place = "upstream", head = 8 }], exits = ["downstream"] }]
[analysis.stress]
materials = [{ id = "fill", law = "elastic", modulus = 5e7, poisson = 0.3, density = 2000 }]
supports = [{ place = "base", axes = ["x", "y"] }]
stages = [
  { id = "built", acceleration = [0, -9.81] },
  { id = "filled", acceleration = [0, -9.81], seepage = "full" },
]
```

**Mesh.** `domain` is `plane_stress`, `plane_strain`, `axisymmetric`, or `solid`. Y goes up in the plane
and Z in space; in `axisymmetric`, x is the radius, and forces and discharges are those of the whole ring.
There are two ways to give it:

- `blocks`: quadrilaterals or hexahedra with straight edges, each one with its `divisions`. Blocks that
  touch along a whole side join there. If their divisions differ, or if they touch along part of a side,
  it is an error that says where. The results then have `mesh`, with the nodes and cells.
- `nodes`, as `[[x, y], ...]`, and `cells`, a list of nodes for each shape and material. Nodes are counted
  from 0. Use it for curved sides, triangles (`tri6`), and tetrahedra (`tet10`).

`places` name the parts where something acts: a `line`, a `box`, or a list of `nodes`. Pressures and other
things that act on sides take those of the outline with all their nodes in the place.

Use `quad4` and `hex8` for everything: they bend and keep their volume without locking. `quad8` is the most
accurate in elasticity; with plastic or nearly incompressible materials use `quad8_reduced` instead.

**Seepage.** Without `free_surface`, every pore is full of water, as under a dam. With it, the ground above
the surface is dry, and `exits` are the places open to the air where water may come out: give all that could
be wet, or the water piles up behind them. `head` is a level, in the height of the mesh. There is no suction.
Each place gives its own `inflow`, and a node in two places counts in both: at the corner where two wet
sides meet, do not add them.

**Heat.** `intervals` are groups of equal steps, with a result at the end of each group; without them, the
run is steady. The first steps after a sudden change must not be shorter than
`0.6 · capacity · size² / conductivity`, with the size of the cells, or the temperature waves next to it.
The heat of hydration is a curve of heat against age, and with `activation` the temperature hastens it.

**Stages.** A stage has everything that acts at its end. It replaces what the one before had, so repeat the
weight in each one. It goes on from the stage before, unless `after` names another one, or `restart` begins
from the body without loads. That matters with plastic materials, which remember.

- `seepage = "full"` takes the pore pressure of that flow. The water in contact with the places of its
  `heads` also pushes on their sides: do not add it to `pressures`. Give the density of the wet ground.
  `pushes = false` in a head leaves that push out. A place with a head must reach the level of
  the water, with a node there: a `line` that ends between two nodes of a side is an error.
- `temperature = { run = "pour", interval = "day30", reference = 20 }` takes that temperature less the one
  at which the body has no stress.

**Results.** Stresses are effective, positive in tension. They are smooth values at the nodes of each
material, with their three `principal` ones from the largest tension down, and `stress_error` is their estimated relative error: over 0.1, refine near `worst_cell`. The
values at the integration points, which are many, come only with `points = true`.

**When a stage does not reach its load.** `reached` is then under 1, `API-W-STAGE-STOPPED` warns, the
results are those of that part of the load, and the stages that go on from it only have a `reason`. It is
usually the collapse, but read the limits below.

**Safety factor.** `strength_reductions` divides the strength of the materials until the loads of a stage
find no equilibrium. `factor` is the largest value that holds and `collapse` the smallest one that does not.
No slip surface is assumed: `plastic_strains` draws it. Give an elastic law to what must not fail.

**Limits, with what was measured.**

- A mesh is stronger than the body. The collapse load of a strip footing on clay was 3.5 to 5.4 % high with
  eight elements under half of it; with a friction of 20°, 20.7 % and then 9.2 % when the elements were
  halved. Always compare two meshes. If the second one lowers the load by some amount, the exact one is
  about as much below that.
- With much less dilatancy than friction, the load may stop long before the collapse. A footing on ground
  of 30° without dilatancy stopped at 25 % of it. Take `reached` there as a lower bound, or set
  `dilatancy_angle` equal to `friction_angle` and compare. `strength_reductions` avoids it for
  `mohr_coulomb`, with the reduced strength of Davis, a little on the safe side: 1.34 to 1.36 for a slope
  published with 1.38 to 1.4. `drucker_prager` keeps its own flow.
- `tet10` with a Poisson ratio of 0.4999 had 5 % of error in displacements, and its stresses at the
  integration points were useless. The same happens to `quad8`. Use `hex8` and `quad8_reduced`.
- `mohr_coulomb` and `drucker_prager` resist tension, up to the cohesion over the tangent of the friction.
  Look at `largest_tension`.
- Stress at a sharp corner grows with a finer mesh, and so does `largest_gradient`.
- Small displacements, no hardening, no consolidation: water loads the ground, and the ground does not
  change the flow. The displacement of a support acts from the first stage on.

**Size.** A mesh has at most 50 000 nodes in the plane and 16 000 in space. A list written in the document
has at most 16 384 entries, so `nodes` stops there; `cells` too, for each of its groups. `blocks` have no
such limit. The results have at most 250 000 rows: about a node in a stage each, and one more for each
integration point with `points`. Time of one core and memory, in release:

| Case | Nodes | Time | Memory |
|---|---|---|---|
| Elastic stage, 100 × 100 `quad4` | 10 201 | 1.0 s | 0.13 GB |
| Elastic stage, 200 × 200 `quad4` | 40 401 | 8 s | 0.52 GB |
| Free surface and two stages, 100 × 100 | 10 201 | 7 s | 0.14 GB |
| Hydration with `activation`, 240 steps, 100 × 100 | 10 201 | 29 s | 0.08 GB |
| Elastic stage, 16 × 16 × 16 `hex8` | 4 913 | 5 s | 0.33 GB |
| Elastic stage, 24 × 24 × 24 `hex8` | 15 625 | 46 s | 1.2 GB |
| Safety factor of a slope, 64 × 32 `quad4` | 2 145 | 74 s | 0.06 GB |

Plastic analyses are the slow ones: find the factor with a coarse mesh first.

[Example](../crates/engine-api/fixtures/input/valid/solids.json). Derivation, tests, and limits:
[ENG-ELM-014](../provenance/ENG-ELM-014.md).

### 7.7. Layered profile and consolidation

The `soilProfile` and `consolidation1d` methods use `analyses[0].options` and require
an empty structural model and empty case/combination collections. They do not require
artificial nodes or DOFs. Output adds only `geotechnical` to
`results/1`; historical structural outputs do not receive that property.

A geotechnical datum always includes value and provenance:
`{"value": 10, "provenance": "assumed"}`. The other origins are `measured`; `correlated`, from another
measurement by a correlation, as what `soilTests` estimates; and `range`, a value taken from the usual
range of the soil. The origin changes no other result. The engine retains the paths of all assumed
parameters in `assumed_parameters`, and those of the last two, if there are any, in
`correlated_parameters` and `range_parameters`.
A missing physical datum required by the domain returns `ENG-E-0003`, without
substitutions. Incompatible ranges use `ENG-E-0010`; nonfinite data/results
use `ENG-E-0008`. Nonfinite JSON numbers and NaN/±Infinity tokens are rejected
lexically with `ENG-E-0008`.

`soilProfile` receives `layers` ordered from ground level, `groundwater_depth_m`,
`water_unit_weight_kn_m3` and `depths_m`. Each layer declares `thickness_m`,
`gamma_kn_m3` and, if partly underwater, `gamma_sat_kn_m3`.
Unit weights and groundwater level require provenance; γw and zw are
mandatory even in dry conditions. Depth is positive downward, within
the profile, without extrapolation. `states[]` returns `total_vertical_kpa`,
`pore_pressure_kpa` and `effective_vertical_kpa`, compression positive, with
`σ'v=σv−u` and hydrostatic pressure. Negative effective stresses are not clipped.
[Hydrostatic fixture](../crates/engine-api/fixtures/input/valid/sfc010-soil.json).

`consolidation1d` receives layers with `thickness_m`, `cv_m2_s`, `mv_per_kpa`,
`k_m_s` (all with provenance) and `elements`. `water_unit_weight_kn_m3` is required.
The three soil properties are related by `cv=k/(mv γw)`: give two and the result returns the
third in `derived`, as `{"layer": 0, "k_m_s": 1.96e-9}`; give all three and they must agree
to 1e-10. With fewer than two the layer is rejected with `ENG-E-0003`. `drainage` accepts
`top`, `bottom` or `double`. The `history` contains
`time_s`/`delta_stress_kpa` points with increasing time from zero; interpolation is linear.
`output_times_s` is increasing, nonnegative and within the history.
`theta` in [0,1] and positive `max_step_s` are explicit. Layers may have
different properties and share nodes at their interfaces.

Output contains common `depths_m` and states with nodal excess pressure
`excess_pore_pressure_kpa`, `settlement_m` and `mean_degree`. The mean degree is
null with zero stress increment and may leave [0,1] during unloading.
Finite discretization can produce nonzero initial settlement due to the drain;
it is neither modified nor clipped. The domain retains its limits of 2048 elements,
8000000 output nodal values and 1000000 substeps per interval. The boundary
also applies the following public caps, before integration:

| `engine_api` constant | Cap | Rejection (`invalid`, exit 2) |
| --- | ---: | --- |
| `MAX_CONSOLIDATION_WORK` (r2, retained) | 50_000_000 substeps × elements | `API-E-CONSOLIDATION-WORK` |
| `MAX_CONSOLIDATION_COST` (r3) | 500_000_000 | `API-E-CONSOLIDATION-COST` |
| `MAX_CONSOLIDATION_SEGMENTS` (r3) | 256 history/output intervals | `API-E-CONSOLIDATION-COST` |
| `MAX_CONSOLIDATION_SUBSTEPS` (r3) | 100_000 aggregate substeps | `API-E-CONSOLIDATION-COST` |

The dense cost is `Σ_intervalos n³ + Σ_subpasos n²`, where `n` is the number
of free nodes: total elements for single drainage, elements minus one for
double drainage. Each interval between load breakpoints and output times contributes
`max(1, ceil(intervalo/max_step_s))` substeps. The **entire** history is counted,
even after the last requested output, without discounting factor
reuse. Sums, powers and products use saturating `u128`; a nonfinite quotient
also saturates. The r2 bound is checked first. The interval cap
also limits history to 257 points; the cost implies at most 793
elements with single drainage or 794 with double drainage. No other mesh cap is needed.
Interval and substep caps bound the fixed work for small meshes.
Reduce history/mesh/outputs or increase `max_step_s` if the input is rejected.

Release calibration on this machine and accepted extreme cases:
[r3 provenance](../provenance/ENG-SFC-010.md#r3--revisión-j4-h1).
The goal is completion in a few seconds (≤ approximately 5 s); no deadline
is promised on other machines, targets or debug profiles. The backend
remains dense: O(n³) per factorization and O(n²) per solve.

`ConsolidationProfile::solve_with_cancel` queries the closure before
combine/factorize of each interval, between blocks of up to 16 columns of the
reference factorization and before each substep. The facade connects the
`CancelToken` and returns `API-I-CANCELLED` (`cancelled`, exit 5), without partial
outputs. Equilibration and each dense solve remain indivisible.
`solve` uses a false-returning closure. Only the reference backend reuses the last
factor if consecutive `dt` values match bitwise: M, K and theta are immutable and
the matrix and factor are identical. A different dt invalidates the cache.
Caller-supplied backends retain every factorization call.
Operation order, time partitioning and results are preserved;
progress is still reported before/after integration.
[Multilayer Terzaghi fixture](../crates/engine-api/fixtures/input/valid/sfc010-consolidation.json).

#### Drains, lifts, preloads, and secondary compression

All of it is optional, in the options of `consolidation1d`, and adds to `history`:

```toml
[analysis]
method = "consolidation1d"
drainage = "double"
theta = 1
max_step_s = 172800
output_times_s = [23328000, 630720000]
water_unit_weight_kn_m3 = { value = 9.81, provenance = "measured" }
drains = { layout = "triangle", spacing_m = 1.4, band_m = [0.1, 0.004], depth_m = 12, smear = { diameter_m = 0.16, permeability_ratio = 2.5 }, discharge_m3_s = 5e-6 }
secondary = { origin_s = 5184000, primary_degree = 0.95 }

[[analysis.goals]]
settlement_m = 0.4

[[analysis.lifts]]
pressure_kpa = { value = 40, provenance = "measured" }
placed_s = [0, 2592000]
embankment = { half_crest_m = 9, slope_m = 8 }

[[analysis.lifts]]
pressure_kpa = { value = 25, provenance = "measured" }
placed_s = [2592000, 3456000]
removed_s = [23328000, 24192000]

[[analysis.layers]]
thickness_m = { value = 12, provenance = "measured" }
cv_m2_s = { value = 3e-8, provenance = "measured" }
mv_per_kpa = { value = 0.0009, provenance = "measured" }
kh_m_s = { value = 5.3e-10, provenance = "assumed" }
secondary_ratio = { value = 0.006, provenance = "measured" }
elements = 24
```

- **`drains`** take water at every depth, by Barron with equal strains and Hansbo. The spacing goes as
  `layout` and `spacing_m`, or as `influence_m`; the size, as `diameter_m` or `band_m`. `smear` is the soil
  disturbed around each one, and `discharge_m3_s` what one carries under a unit gradient: without them there is
  no smear and no resistance. Every layer needs `kh_m_s`, and the drains must end at a node. The vertical flow
  goes on at the same time, so do not combine the two degrees by hand.
- **`lifts`** go on in a straight line between two times and may come off: stages of an embankment, or a
  surcharge. The same time twice is a sudden load. With `embankment` the stress is that of a long trapezoid on
  an elastic half-space, and falls with the depth; each state has it in `lift_stress_kpa`. All of the stress goes
  to the water first. The history must last until the last lift.
- **`goals`** ask when the ground gets to a `settlement_m`, a `degree` or an `effective_stress_kpa` at every
  depth. The result has a time for each in `goals`, or null. For a preload, put the surcharge without
  `removed_s` and ask for the final settlement of the permanent load; then remove it at that time and run again.
  A `degree` is over the final settlement under the loads at the end of the history, not of that moment.
- **`secondary`** adds `secondary_ratio·H·log((t − origin_s)/(tp − origin_s))`, with `tp` the time in
  `primary_end_s`. It goes apart, in `secondary_m`. The engine does not lower the ratio after a surcharge:
  give the one of the overconsolidated soil if there is one.

`mv` does not change with the stress: for a load that goes over the preconsolidation, give the one between
the first and the last stress. [Example](../crates/engine-api/fixtures/input/valid/vertical-drains.json).
Formulas, sources, and limits: [ENG-GEO-026](../provenance/ENG-GEO-026.md).

All three surfaces discover these contracts with `schema("engine-input/1")`,
`schema("results/1")`, `capabilities` and `explain`; Python also publishes its DTOs
with optional fields. Parity tests compare canonical bytes of each
fixture, extracting the document from the CLI envelope when appropriate.
