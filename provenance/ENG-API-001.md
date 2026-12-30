# Clean-room log · ENG-API-001

- Ticket / PR: ENG-API-001 · engine-api facade · increment 1 · branch j2/eng-api-001.
- Author(s): Codex gpt-6.1-sol high under the direction of J2, 2026-10-14 America/Guayaquil.
- Role: implementer.
- Implemented contract: engine-input/1 (parsing and topological validation); results/1 (reserved static schema); metadata, catalog, canonical JSON, progress and cancellation.
- Permitted sources used: local ticket /workspace/fu/tickets/ENG-API-001.txt and engine-cli-py-plan.md (data context); docs/CONVENCION_EJES.md, sections «Global axes and dimension» and «Actions, displacements and rotations»; own APIs of engine-core, engine-model and engine-analysis::results; JSON Schema Draft 2020-12 (declarative structure, without network consultation).
- Original derivations: DTO-to-domain mapping and canonicalization described in crates/engine-api/README.md; no mechanical derivations or solver changes.
- Third-party code copied: none. Dependencies serde 1.0.229 (derive) and serde_json 1.0.154 (float_roundtrip) from the local registry, only in engine-api; Cargo offline.
- Validation: contract and binary64 representation oracles; own catalog/domain diagnostics; determinism, -0.0, cancellation before starting and between all stages. No external numerical oracle.
- Oracle comparison (sibling repo, informational): no.
- Declaration: "No consulté código fuente de OpenSees, Stabileo ni derivados para este ticket."
- Clean-room reviewer: PENDING (J4).

Scope: run is not implemented in this increment; README details
linearStatic → results/1 recovery, SHA-256, combinations and other pending methods.

Offline checks with `CARGO_TARGET_DIR=/workspace/.cargo-target` and the
installed stable toolchain (`PATH=/home/box/.cargo/bin:$PATH`, Rust 1.99.0):

- `cargo fmt --all -- --check`: OK.
- `cargo clippy --offline --workspace --all-targets -- -D warnings`: OK.
- `cargo test --offline --workspace`: OK, 431 tests (15 new engine-api tests), 0 failed/ignored.
- `RUSTDOCFLAGS="-D warnings" cargo doc --offline --no-deps --workspace`: OK.
- `cargo check --offline --workspace --target wasm32-unknown-unknown`: OK.
- Cargo metadata: engine-api in members/default-members, sole consumer of serde/serde_json; engine versions aligned at 0.1.0.
- JSON Schema documents: JSON structure and local references verified, without network.
- `bash clean-room/check.sh origin/main`: OK on the diff prepared for commit (including new files); human clean-room review pending from J4.

## Increment 2a · 2026-10-14

- Ticket / PR: ENG-API-001 · draft PR #88 · branch j2/eng-api-001.
- Author: Codex gpt-6.1-sol high under J2, 2026-10-14 America/Guayaquil.
- Role: implementer. Clean-room reviewer: PENDING (J4).
- Contract: run(engine-input/1, cancel, progress) → canonical results/1;
  linearStatic, nodal/all-member recovery and combinations;
  Outcome/Status and codes 0/1/2/3/4/5/6 reserved/70. SHA-256 of canonical input.
- Permitted sources: ticket ENG-API-001.txt and CLI Interface section of
  engine-cli-py-plan.md as data; previous engine-api contract and README;
  own APIs of engine-model, engine-analysis (StaticLinear, CaseResults::recover,
  combine), engine-assembly and own frame/truss factories. No network.
- Original derivations: cantilever equilibrium R=P, M=PL; integration of
  EI y''=−P(L−x) with y(0)=y'(0)=0 → y(L)=−PL³/(3EI). Uniformly loaded supported beam:
  symmetry and equilibrium → R=wL/2; M(x)=wx(L−x)/2, root M'=0 at L/2 → wL²/8.
  Bar: EAδ/L=P → δ=PL/EA. Combination: component-by-component sum
  1,2D+1,6L; combination prescribed values warned about according to #85, repeated ones rejected.
- Consistency #69: a MemberLoad collection per case/member feeds both
  load_vector and MemberRecovery; all members are recovered. Union of
  critical stations for combination compatibility, without changing the solver.
- Open follow-ups: #85 emits API-W-COMBINED-PRESCRIBED and warning whenever
  there are prescribed values in combined output; #84 emits API-W-DIAPHRAGM-RECOVERY
  and warning. The facade smoke test does not declare domain coverage closed.
- Third-party code copied: none. Existing serde/serde_json dependencies
  and sha2 0.10.9 (local registry); Cargo offline. No code from other engines,
  no external oracles or network access.
- Declaration: "No consulté código fuente de OpenSees, Stabileo ni derivados para este ticket."
- Validation: 16 new facade tests, based on the original derivations
  above and contracts; determinism and SHA with permuted keys/-0.0,
  cancellation before starting and at the seven boundaries of two cases, Unsupported
  methods, invalid input, mechanism, warnings, repeated settlements,
  multiple members and combination station compatibility.

## Completion of increment 2a · J4 r22 · 2026-10-14

- Ticket / PR: ENG-API-001 · draft PR #88 · branch j2/eng-api-001;
  review of WIP 19e297f after merge eed09df from origin/main.
- Author: Codex gpt-6.1-sol high under J2, 2026-10-14 America/Guayaquil.
- Role: implementer. Clean-room reviewer: PENDING (J4).
- Permitted sources: /workspace/fu/papi2a.txt, ENG-API-001.txt and
  engine-cli-py-plan.md (scope data); own workspace implementation and contracts,
  engine-api README and schemas. No network queries.
- J4 r22: public constants documented for UTF-8 bytes, nodes, members,
  cases, total nodal/member loads, combinations, depth and
  auxiliary array entries. Own lexical inspection without recursion or input
  tree, before serde parsing and the model/solver; errors name
  the limit and maximum, with InvalidInput / API-E-INPUT / exit 2.
- Numbers: token check before serde; negative integers limited
  to i64 and nonnegative ones to u64, without silent degradation to float. f64 overflow,
  including -1e400, rejected. Output canonicalization over Value, retaining
  -0.0 normalization and determinism, without applying input limits to results/1.
- License: literal AGPL-3.0-only in engine-api, like bindings/python.
- Capabilities: run true for linearStatic and combinations; pDelta, modal and
  responseSpectrum remain Unsupported (3). Warnings from #84/#85
  and rejection of repeated settlements are retained; those follow-ups are not closed.
- Additional original derivations: D3 cantilever along X with force in Z,
  EI_y z''=−P(L−x) and integration with z(0)=z'(0)=0 → z(L)=−PL³/(3EI_y);
  r×F=+PL e_y → reaction −PL e_y. Axial D3 bar: EAδ/L=P → δ=PL/EA,
  equilibrium R=−P. No solver modification or external numerical oracle.
- Additional tests: eight for inclusive boundaries and exceeding limits before
  parsing, escaped keys, strings, UTF-8, accumulated loads, giant
  integers and f64 overflow, prior cancellation; two analytical tests for frame3d and
  truss3d. Numerical rejection is extended in complete run inputs.
- Third-party code copied: none. Already available local registry dependencies
  (serde, serde_json and sha2); all Cargo checks offline.
- Declaration: "No consulté código fuente de OpenSees, Stabileo ni derivados para este ticket."

Final checks on the full increment, including bindings/python
as a workspace member, with `CARGO_TARGET_DIR=/workspace/.cargo-target`,
`CARGO_NET_OFFLINE=true` and Rust 1.99.0 (`PATH=/home/box/.cargo/bin:$PATH`):

- `cargo fmt --all -- --check`: OK.
- `cargo clippy --offline --workspace --all-targets -- -D warnings`: OK.
- `cargo test --offline --workspace`: OK, 462 tests, 0 failed/ignored;
  engine-api: 41 (15 facade, 8 limits, 18 run).
- `RUSTDOCFLAGS="-D warnings" cargo doc --offline --no-deps --workspace`: OK.
- `cargo check --offline --workspace --target wasm32-unknown-unknown`: OK.
- `git diff --check`: OK. No panic/unwrap/expect in the engine-api library;
  no changes to docs/CLEAN_ROOM.md, .github/** or clean-room/**.
- `bash clean-room/check.sh origin/main`: OK on the diff prepared for
  commit, including new files. Human review PENDING (J4).

## Increment 2c · 2026-10-14

- Ticket / PR: ENG-API-001 · draft PR #88 · branch j2/eng-api-001.
- Author: Codex gpt-6.1-sol high under J2, 2026-10-14 America/Guayaquil.
- Role: implementer. Clean-room reviewer: PENDING (J4).
- Contract: run of linearStatic, pDelta, modal and responseSpectrum → canonical
  results/1 and SHA-256; capabilities publishes run:true for all four methods.
  One analysis per input, explicit mechanical options, without code factors.
- Permitted sources: own APIs and documentation of engine-analysis (pdelta,
  modal, spectrum), engine-assembly, engine-loads::mass and engine-linalg;
  previous engine-api contract and increment requirements received from J2.
  No sibling repositories or external numerical oracles were consulted.
- Original modal derivation: bar equilibrium EAδ/L=F → k=EA/L;
  m u''+ku=0 → ω²=k/m, f=ω/(2π), T=2π/ω. For 1 DOF, φ=1/√m,
  Γ=√m, M*=m and participation=1. Two independent bars: eigenvalues
  20/80 s⁻² with m=5 kg per DOF; participation of 50% per mode.
- Original spectral derivation: q=Γ Sa/ω², u=φq=Sa/ω² and V=m Sa;
  test constants Sa=3 m/s², k=100 N/m, m=5 kg → u=0,15 m, V=15 N.
  In two independent oscillators, each DOF responds to its sole mode;
  weighted directional sum with factors 1/2 multiplies the response by 3.
- Original P-Delta derivation: EI y''''+P y''=0, y(0)=y'(0)=0,
  y''(L)=0 and EI y'''(L)+P y'(L)=−H. Integrating and solving constants:
  y(L)=(H L/P)(tan α/α−1), α=L√(P/EI);
  A=y(L)/(HL³/(3EI))=3(tan α−α)/α³. First pole α=π/2 →
  Pcr=π²EI/(4L²). P/Pcr=0,2: comparison with 1/(1−P/Pcr) at 0,4%
  due to first-pole approximation; mesh error decreases between 4/8 elements
  and with 8 is <1e−5 against the exact solution, iterative tolerance 1e−10.
- Masses: uses explicit nodal masses or masses_from_case/system_case (including
  equivalent member forces), simultaneous sources rejected; user's factor and
  gravity. Does not incorporate rho automatically or condense massless
  DOFs. Suction retains ENG-E-0010 / invalid / 2, without additional tolerance.
- Open follow-ups: #86 always emits API-W-MASS-PROJECTION when
  converting load to mass, also on failure; warns of rejection due to rounding with
  gravity not aligned with axes. #78 emits API-W-PDELTA-INERTIA when reporting
  2×2 blocks in the inertia (or unknown metadata), also in unstable.
  Pivot metadata is published without changing copysign or certifying its test.
  #84(c): `cases` keeps only independent lateral displacements and reactions,
  without member forces. Since ENG-ANL-008, `combinations` holds gravity and
  lateral loads together, with member forces. Retains
  previous warnings #84/#85. No follow-up is declared closed.
- P-Delta: registers geometric producers per member; gravity with member
  loads is rejected as Unsupported because the producer recovers N from
  deformations without member load correction. Convergence retains
  options, inertia and metrics per iteration; NotConverged/Unstable → code 4.
- Progress/cancellation: cooperative callbacks in the domain after gravity and
  each P-Delta iteration, after the eigensolver and each modal mode, and for each
  spectral mode/direction. Each solve/eigensolver is indivisible. Cancellation
  removes all partial responses; no changes to accepted state.
- Third-party code copied: none. Existing serde/serde_json/sha2 from the local
  registry; own engine-loads dependency added to engine-api. No network.
- Declaration: "No consulté código fuente de OpenSees, Stabileo ni derivados para este ticket."
- Tests: analytical oracles above; deterministic SHA and bytes; all
  cancellation boundaries, including two modes/directions; invalid inputs,
  suction, masses from member loads, warning with oblique gravity and
  2×2 warning even on failure. Warning test #78 does not test or close copysign.

Final verification of increment 2c, with `CARGO_TARGET_DIR=/workspace/.cargo-target`,
`CARGO_NET_OFFLINE=true` and Rust 1.99.0 (`PATH=/home/box/.cargo/bin:$PATH`):

- `cargo fmt --all -- --check`: OK.
- `cargo clippy --offline --workspace --all-targets -- -D warnings`: OK.
- `cargo test --offline --workspace`: OK, 474 tests, 0 failed/ignored;
  engine-api: 53 (12 dynamic, 15 facade, 8 limits, 18 run).
- `RUSTDOCFLAGS="-D warnings" cargo doc --offline --no-deps --workspace`: OK.
- `cargo check --offline --workspace --target wasm32-unknown-unknown`: OK.
- JSON Schema: documents parsed and all local references checked,
  without network or new schema-validation dependencies.
- `git diff --check`: OK; no panic/unwrap/expect in the engine-api library.
- `bash clean-room/check.sh origin/main`: OK on the diff prepared for commit,
  including new files. No changes to docs/CLEAN_ROOM.md, .github/** or
  clean-room/**. Human clean-room review PENDING (J4).

## Prepared linearStatic displacements · 2026-11-04

- Ticket / PR: MAM-107 fragment only. ENG-VAL-004 stays in progress. This note
  does not approve a time or memory budget and does not close MAM-107.
- Author: Grok 4.7, implementation session, 2026-11-04.
- Role: implementer. Clean-room reviewer: PENDING (J4). J4 is not signed by an agent.
- Contract: `PreparedLinear::prepare` plus `displacements` for one `linearStatic`
  analysis and no combinations. `run` still emits the same canonical `results/1`
  bytes. `capabilities.operations` gains `prepare`. Python: `prepare` /
  `PreparedLinear.displacements`.
- Permitted sources: the existing engine-api `run` path, `StaticLinear` and
  `LinearSystem::solve_cases` / `factorize_reduced` in this repository,
  `Constraints::expand`, and the nodal component order in `docs` already used
  by `results/1` (`Ux`…`Rz`, `Dof::index`). No network and no external solver.
- Own derivation: the same reduced system `K_ff q = T_fᵀ(F − K u_0)` already
  solved by `linearStatic`. The factor of `K_ff` is computed once. Each
  `displacements` call substitutes the prepared right-hand sides and expands
  `u = T_f q_f + u_0`. Nodal order is ascending node id, the order
  `CaseResults` already publishes from a `BTreeMap`. −0.0 is stored as +0.0,
  as in the results canonicalization. Member recovery, reactions, equilibrium
  sums, and the results document are not part of this call.
- The discarded pre-serialization of the results value inside `execute` is
  removed. Successful `run` bytes are still produced by the final
  `canonical_value`. Schemas are unchanged.
- Third-party code copied: none.
- Oracle comparison: no. Tests compare `displacements` with this engine's own
  `run` on `axial-bar`, the cantilever fixture, and an in-repo three-bar truss.
  This session had already seen external benchmark printouts for other
  analyses. Those printouts were not used to write or check this path.
- Declaration: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."

Verification in this implementation session, offline locked Cargo, Windows:

- `cargo fmt --all -- --check`: OK.
- `cargo clippy --offline --locked -p engine-api -p engine-assembly -p mamut-engine-py --all-targets -- -D warnings`: OK. Includes the `displacement_loop` example.
- `cargo test --offline --locked -p engine-api --test prepared --test run`: OK. 5 prepared tests and 18 run tests.
- `py -3.12 -m unittest bindings.python.tests.test_prepare bindings.python.tests.test_typing bindings.python.tests.test_version`: OK, 9 tests, against the wheel installed earlier in this session.
- Not run here: workspace clippy, workspace tests, `cargo doc`, wasm32, and `cargo-deny`.
- `bash clean-room/check.sh origin/main`: OK on the staged diff, including new files.
- Human clean-room review remains PENDING (J4).

## MAM-1055 · requisitos de serde para consumidores externos · 2026-12-22

- `engine-api` pedía `serde =1.0.229` y `serde_json =1.0.154`. La primera está retirada
  en crates.io: un proyecto sin el `Cargo.lock` de este repositorio no resolvía.
- Ahora pide `serde 1.0.228` y `serde_json 1.0.154` o posteriores compatibles. El
  `Cargo.lock` no cambia, así que este repositorio compila las mismas versiones.
  `libm` sigue exacta porque fija los bits de los resultados.
- Comprobado con un proyecto externo: resolvió `serde` 1.0.230 y `serde_json` 1.0.157
  y ejecutó `beam-combination.json`. Los otros 14 paquetes de cálculo compilan por separado
  desde Git, con `libm` como única dependencia ajena al motor.
- Terceros copiados: ninguno. Oráculos externos: ninguno.

## MAM-1055 · modelos con funciones y partes sueltas · 2026-12-22

- `engine_api::Structure` arma `engine-input/1` y usa la misma ejecución que `run`, sin
  otro cálculo. `mamut_engine.Structure` arma el mismo documento: una prueba en cada
  lenguaje escribe un modelo con todos los tipos de entrada y exige la misma huella.
- Elecciones propias: los GDL de un nudo son la unión de los que usan sus elementos,
  resortes, diafragmas y restricciones; la orientación es +Z, o +X si las dos
  proyecciones horizontales no pasan de un milésimo de la vertical.
- Los tests comparan con soluciones cerradas: voladizo P L³/(3 E I) en los dos planos;
  dos barras a 45 grados; un grado de libertad T = 2π√(m/k), u = Sa/ω² y V = m Sa;
  columna en voladizo con Pcr = π² E I/(4 L²) y desplome 3(tan a − a)/a³.
- `mamut_engine` da además elementos, leyes, suelos y solver sin modelo. Comprobados con
  12 E I/L³, 6 N/(5 L), la descarga del acero bilineal, la sección fisurada elástica, los
  valores 2 − 2 cos(iπ/(n+1)) de una cadena y la serie de Terzaghi.
- Las cerchas admiten G y no la usan; sus matrices no cambian.
- Terceros copiados: ninguno. Oráculos externos: ninguno.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."

## MAM-1055 · menos copias entre Python y el motor · 2026-12-25

- `run_parsed` devuelve el documento también como valor. La fachada de Python lo recibe
  como objetos y ya no lee el texto por segunda vez.
- La huella se calcula sin copiar antes el documento, con `json-canon`, que ya usaba
  `mamut-canon`. `engine-api` la declara ahora de forma directa: cambia una línea de
  `Cargo.lock` y ninguna crate de `vendor-crates/`.
- Las listas largas del modelo se leen sin copia. No se hace dentro de un enum con
  etiqueta: allí serde aceptaría un número en lugar del nombre de la variante.
- El motor valida lo que escribe `Structure`. Python solo lo revisa si algo falla, para
  dar la ruta del campo.
- Comprobado contra la versión anterior: 5 400 documentos alterados dan el mismo texto,
  error y huella; en 112 ejecuciones de los fixtures, los objetos de Python son los del texto.
- Terceros copiados: ninguno. Oráculos externos: ninguno.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."

## MAM-1055 · comparación con una aplicación · 2026-12-27

`check_usage` recorre los esquemas publicados: sigue `$ref`, `allOf`, `oneOf`, `anyOf`, `then`, `else`, `items` y
`prefixItems`, sin repetir un esquema, así que las definiciones recursivas terminan. No contiene fórmulas ni
código ajeno. Los bloques que pide decidir son los métodos, los elementos, las leyes y los dos primeros niveles de
`engine-input/1`: más hondo, cada campo opcional sería una decisión y nadie mantendría la lista.

## Datos numéricos en los diagnósticos (MAM-1055, fase E)

- Autor: Amp, subagente · 2026-12-27. Revisor de sala limpia: PENDING.
- Fuentes: ninguna externa.

Las aplicaciones leían números y nombres de `cause` con expresiones regulares, y un cambio de redacción las
rompía. `diagnostics[].data` los da aparte: `limit` dice qué límite se pasó, y el resto son sus números en SI y el
lugar. No cambian los códigos ENG-E de esos fallos, porque deciden el estado y el código de salida, y otras
aplicaciones los leen ya; `limit` es el código propio de cada límite.

En el núcleo cada dato es un `EntityRef::Datum` del propio `EngineError`, de modo que se escribe donde nace el
fallo (`engine-linalg`, `engine-assembly`, `engine-analysis`, `engine-design`) y atraviesa las capas sin que ninguna
lo sepa. `EngineError::with` no pisa un dato que ya está: el primero que lo pone es el que mejor lo conoce.
`Diagnostic` los separa de las entidades, que conservan su forma. Sin datos el campo no se escribe.

Comprobado en `crates/engine-api/tests/diagnostic_data.rs`, con cada límite provocado y sus números a mano:
`12EI/L³` para el periodo que falta en la tabla y `π²EI/L²` para la carga de pandeo.

## Matrices del modelo (MAM-1055)

- Autor: Amp · 2026-12-30. Revisor de sala limpia: PENDING.
- Fuentes: ninguna externa.

`matrices` no calcula ninguna rigidez: lee la del mismo ensamblado que usa `run`. Lo único propio es la relación entre
los ejes globales y los de la pieza, `d = T u`, con el giro `u + θ × a` de un brazo rígido `a`, y su dual en fuerzas,
`M − a × F`. Por eso `k_local = B k Bᵀ` no necesita invertir nada.

Comprobado en `crates/engine-api/tests/matrices.rs`: `k d − f` da las fuerzas de extremo de `run` en los ejemplos
lineales, la suma de las piezas da la matriz entera, y los modos y la carga de pandeo de `run` cumplen sus ecuaciones.
