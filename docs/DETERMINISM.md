# Determinism policy · V1 · ENG-CORE-010 (MAM-23)

The same input, engine version, backend, options and build environment
must produce the same canonical `results/1` bytes, including its external
SHA-256. This includes `git_commit` and `target`: changing the target changes
provenance and may change the hash of the complete document. The
`input_sha256` field identifies the canonical input: it is not the result hash. There are no clocks, paths or random state in `run`.

MAM-79 / #143: input parsing rejects integer literals with
`|n| > 2^53-1` before converting them to binary64 or computing JCS; Python applies
the same symmetric range. Thus `2^63-1` and `2^63` cannot be published with an
indistinguishable fingerprint or hide changes in stale detection. Tokens with a decimal point or
exponent retain binary64 semantics; the fingerprint identifies their canonical
value, rather than their lexical spelling. The SDK and computations are unchanged, and the
inputs of the 16 published cases satisfy the range: their hashes are preserved.

## Initial audit of main and #88

Local offline audit, 2026-10-14: `origin/main` = `eed45dd`;
`origin/j2/eng-api-001` / base of this branch = `b270626`, PR #88.
The remote PR status was not queried. The base incorporates main.

| Aspect | main | Base #88 |
| --- | --- | --- |
| Numerical collections | `BTreeMap/BTreeSet`, `Vec`; no hash collections | Same; engine-api also uses BTreeMap and explicitly sorts JSON keys |
| Threads | No `std::thread` or rayon in libraries | Same; cooperative cancellation, indivisible solves |
| ENG-LA-006 backend | Working `ReferenceBackend`; empty faer feature, Unsupported adapter | Same; `run` selects ReferenceBackend |
| Reductions | Sequential loops/iterators; CSR sums duplicates in input order | Same |
| SIMD/FMA | No explicit SIMD or per-CPU numerical dispatch; one explicit `mul_add` in Sturm | Same |
| Seeds | No RNG or seeds in libraries | Same |
| Scalars | std `sqrt`, `hypot`, `sin_cos`, `ln`, `ln_1p`, `exp` | Same; no direct sin/cos/powf calls in libraries |
| Canonical facade | engine-api is not yet in main | `run`, results/1, input_sha256 and two-run tests |

Threads in `engine-linalg/tests/heap_peak.rs` are test instrumentation,
outside `src`; they are not backend numerical execution.

MAM-865 / ENG-SFC-014 (2026-10-21): `engine-cli` may create a single timer
thread when a timeout is configured. It only waits for a monotonic deadline and
sets the atomic token; it does not compute, accumulate results or run progress
callbacks. It is stopped and joined on completion. Without a timeout, that thread is not created.
The cooperative checks added to Newton, static, P-Delta, modal,
recovery, combinations and consolidation, and to the reference kernels
(LDLᵀ, substitution, Cholesky, Jacobi, normalization, Sturm and Guyan), precede
rows/iterations/blocks and preserve expressions, order, pivots and tolerances.
Uncancelled control does not alter results; consolidation/modal bits
and CLI bytes are compared with a long deadline and without a deadline.
The guard allows `thread` only in `crates/engine-cli/src/timeout.rs`; a test
keeps hash collections and Rayon prohibited there, and threads prohibited in the other
source files. This is an adapter exception, without parallel computation.

## V1 configuration and operation order

- One execution thread per analysis. Internal threads, pools, rayon,
  atomics used to accumulate results and parallel reductions are prohibited. `Arc` and the
  cancellation token do not alter numerical order; repeatability uses
  an uncancelled token and callbacks with no effects on the model.
- `ReferenceBackend` without optional features is the V1 configuration. `faer`
  remains a stub, rather than a certified provider. Any new backend
  must declare reduction order, tie-breaking, SIMD/FMA and pass this suite.
- `HashMap/HashSet` are prohibited in numerical paths: indices and traversals
  are ordered with `BTreeMap/BTreeSet` or vectors. Input arrays are not reordered:
  permuting loads or members may change rounding and is not the “same input”.
- There is no randomness today. If a procedure using an RNG is added, its procedure,
  version and seed must be explicitly pinned (V1 seed `0_u64`), without
  system entropy, time or implicit seeds; this requires extending the tests.
- IEEE-754 binary64, ordinary round-to-nearest, ties-to-even; no
  fast-math, reassociation, flush-to-zero or CPU-dependent options such as
  `target-cpu=native`. The contract is not promised under flags that change this.
- No explicit SIMD or target-based kernel selection. Native uses its
  scalar f64 instructions (e.g. SSE2); wasm uses WebAssembly f64, without
  enabling simd128. Autovectorization that preserves semantics may operate
  on independent components; it cannot regroup an f64 reduction.
  Verified builds use ordinary Cargo flags, without special RUSTFLAGS,
  in both debug and release.
- No implicit FMA: separately written multiplication and addition retain
  their rounding steps. **Existing explicit exception:** `modes.rs`, formation of
  `K−σM` for Sturm with `(-sigma).mul_add(mi, ki)`. The sparse form of that matrix uses the same
  expression, in the same file. This is a single rounding by
  contract, in hardware or software, including wasm; it is not replaced with `a*b+c`.

Backend order, determined by the project's own code:

| Operation | Order and tie-breaking |
| --- | --- |
| Dense product | `i` row, `j` column, increasing `k`; left-to-right sum from +0 |
| CSR | Triplets in input order; duplicates summed sequentially; output in increasing `(fila,columna)` order through BTreeMap |
| General solve | Increasing pivot `k`; absolute maximum in `k..n`, ties take the last index (`max_by`); increasing `i,j` elimination; substitution in decreasing row order, increasing `k` terms |
| Equilibration | Row sweeps and maxima in increasing index order; up to 40 deterministic steps |
| LDLᵀ | Increasing active block; maximum diagonal, ties take the last; off-diagonal by increasing `i` and `j<i`, first strict maximum; lower-triangle update in increasing `i,j` |
| LDLᵀ solve | Increasing RHS; forward substitution with increasing rows and terms; D blocks in factorization order; back substitution with decreasing rows and increasing terms |
| Cholesky | Increasing `i`, increasing `j≤i`, subtraction of products with increasing `k<j` |
| Jacobi | Search with increasing `i`, increasing `j<i`, first strict maximum; rotations in that order; eigenvalues with stable ascending sort (`total_cmp`), ties preserve index |
| Sparse LDLᵀ (assembled matrices, 96 DOFs or more) | Groups of DOFs with equal neighbours by minimum degree, ties take the lowest index; blocks in elimination-tree order; original entries by increasing row, then children in increasing order; wide blocks in panels of 64 columns; rank updates in passes of four columns, grouped `(c0+c1)+(c2+c3)`; four RHS per pass with the operations of one RHS each; one refinement step per RHS |
| Sparse modes | Fixed starting block without RNG; two orthogonalization passes in basis order; projected problem with the Jacobi above; Sturm cuts tried in a fixed order |
| Modal normalization | Increasing columns; norm with increasing `i,j`; dominant component with max_by (last on a tie), positive sign |

Assembly traverses contributions in received order, with DOFs ordered by
NodeId and component. Combinations traverse terms in the given order;
SRSS/CQC traverse modes and pair indices in increasing order. No sum is distributed
among workers. The policy does not change tolerances, pivots or the solver.

## Scalar functions: libm approved by Jonathan 2026-10-14

The V1 policy is **libm 0.2.16, MIT license**, approved by Jonathan on
2026-10-14. The previous decision to retain std because libm was absent from the
offline registry is superseded. The local registry now contains this version;
it was incorporated without network access or code from other engines.

`Cargo.toml` pins `libm = { version = "=0.2.16", default-features = false }` in
workspace.dependencies; engine-core inherits it. `Cargo.lock` adds only
libm 0.2.16 (checksum `b6d2cec3eae94f9f509c767b45932f1ada8350c4bdb85af2fcab4a3c14807981`)
and its edge from engine-core. Disabling the default `arch` feature
selects generic Rust implementations, without architecture-specific kernels.
No unstable features or optional libm intrinsics are enabled.

`engine_core::math` is the sole entry point for scalar functions. It centralizes
sin/cos/sin_cos, tan and inverse trigonometric functions, hyperbolic functions and their inverses, exp,
exp2, exp_m1, ln, ln_1p, log/log2/log10, powf/powi, atan2, hypot and cbrt. Uses
in libraries, examples and tests of engine crates go through that module.
`sin_cos` uses libm::sincos and preserves the (sine, cosine) pair. `powi(x,n)` uses
libm::pow(x,f64::from(n)): every i32 converts exactly, including MIN/MAX;
it may round differently from std::powi multiplications. `log(x,base)`
specifies two natural logarithms and a division. Domains, finiteness
validation, tolerances, reduction order and the explicit Sturm FMA are unchanged.

**Documented exception:** math::sqrt retains std `f64::sqrt`. IEEE-754
requires correctly rounded square roots (nearest, ties-to-even) for
finite nonnegative operands. This does not mean an irrational root is
exactly representable. Subnormals and signed zeros are included in the
bit comparison across targets. libm does not guarantee correct rounding of all its transcendentals;
its implementation is pinned for repeatability. NaN payload identity is not
promised; analysis paths reject nonfinite results.

hypot is not replaced with sqrt(x*x+y*y): math::hypot retains libm::hypot and its
protection against overflow/underflow.

| Migrated path | Functions |
| --- | --- |
| model geometry, frame/frame3d/truss/spring, results, masses/directions | hypot |
| ReferenceBackend: LDLᵀ, Jacobi, Cholesky, equilibration and normalization | hypot and sqrt (IEEE exception) |
| Modal and SRSS/CQC | sqrt, hypot, powi |
| Log-log spectrum interpolation and distance between periods | ln, ln_1p, exp |
| Load rotation/integration and contract conformance | sin_cos, sqrt |
| Analytical references and examples/tests | Also sin/cos/tan, cosh/tanh, powf/powi; same scalar policy |

## Tests and reproducible offline comparison across targets

`engine-linalg/tests/determinism_guard.rs` maintains the collection and thread
guard over `crates/*/src/**/*.rs`: it rejects HashMap, HashSet, thread, rayon and
rayon_*. It adds a scalar guard over **all Rust files in crates/**,
including tests and examples and future crates. Only
engine-core/src/math.rs is exempted for transcendentals and libm. It rejects methods such as
`x.sin()` and `x.r#sin()`, UFCS/references such as `f64::sin` or `Real::sin`,
and direct libm access/imports outside the module. It also requires centralizing
sqrt. It permits `engine_core::math::función` and the shorthand `math::función`
only with unaliased `use engine_core::math;`: it rejects `as math`, primitive
aliases, individual function imports and redefinitions of the reserved name
math. It checks the complete path, rejecting `other::math::función`.
Inside macros it rejects scalar identifiers without that path, for example
`call!(x, exp)`; it preserves data receivers such as `log.acceleration(...)`.
`mul_add` is permitted only in engine-linalg/src/modes.rs, including checks for
raw identifiers and macro arguments.

`include!` and `#[path = "..."]` accept only literal paths ending in .rs,
whose target, canonicalized relative to the source directory, must belong to
the inspected Rust inventory in crates/**. Other extensions,
computed paths (concat!/env!, etc.) and missing targets or targets outside the
inventory are rejected. It also checks `path` inside `cfg_attr`, including nested forms,
with whitespace and raw strings, without exempting math.rs or examples/.
`include_str!` and `include_bytes!` may include data with other extensions.

FU2 #107 (J4 r27) added the prohibition of `#[link_name = ...]` and
`extern` blocks, with a blanket exception for examples/. FU3 (J4 r29/r30) removes
that blanket exception: in **all Rust files in crates/** it rejects `link_name`,
`export_name`, `extern "..." { ... }` / `extern { ... }` blocks and the
`asm!`, `global_asm!`, `naked_asm!` macros, including `core::arch::` and
`std::arch::` paths, whitespace and raw identifiers. It visits nested `cfg_attr`
attributes and `#[unsafe(...)]` wrappers regardless of the condition.
It also rejects attributes with metavariables (`#[$attr]`, `#[$($a)*]`, etc.)
and `extern` with variable ABI/tokens (`extern $abi {}`, `extern $($t)*`,
`extern "C" $body`), including inside `macro_rules!`. It does not need to expand
macros to close those uninspected-code paths.

Until this change, the unsafe exception for tests/examples was conventional:
FU2 required `forbid(unsafe_code)` in libraries, without encoding permissions for
those directories, and exempted examples/ wholesale from its FFI check.
The guard now prohibits unsafe, assembly, export_name, no_mangle, link_name
and extern blocks or functions/types in crates/*/tests/** and crates/*/examples/**,
except for the explicit `SOURCE_POLICY_EXCEPTIONS` list, by exact path and
construct:

- `engine-linalg/tests/heap_peak.rs`: unsafe only to instrument GlobalAlloc.
- `engine-api/examples/determinism_wasm.rs`: only no_mangle and public
  extern "C" functions for its wasm ABI; no unsafe permission.
- `engine-validation/examples/winkler_wasm.rs`: the same two permissions for
  its wasm ABI; no unsafe permission.

The guard fails if a listed file disappears or stops using
**any** authorized construct, even if it retains another.
No exception permits assembly, export_name, link_name, extern blocks,
variable attributes/extern or relaxes include!/path or scalar rules.
`extern crate` retains the previous prohibitions. In src/, functions and
types with extern ABI remain distinct from import blocks.

Each crates/*/src/lib.rs library declares `#![forbid(unsafe_code)]` at the
root, unconditionally, and the guard checks its presence. The explicit
`UNSAFE_LIBRARY_EXCEPTIONS` list is empty: all fifteen libraries
compile without unsafe. The Python binding also compiles with the prohibition
despite its PyO3 macros; it is added there and checked separately. vendor/**
is not inspected. The `unsafe impl GlobalAlloc` and its System calls
in engine-linalg/tests/heap_peak.rs instrument an integration test;
they are not library code and do not require exempting engine-linalg.

The guard ignores comments, ordinary/raw strings and char literals. Five
pairs of positive/negative text fixtures cover FU #105; FU2 adds
five specific negative tests (non-.rs path, target outside the inventory,
link_name, extern block and missing forbid), checked by removing each
rule separately, plus positives for comments, strings,
nested attributes and inspected Rust targets. FU3 adds negatives per
construct, directly and inside macros with three delimiters, in src/,
tests/ and examples/; it also checks minimal permissions, exact paths and
obsolete exceptions by permission or file. They are checked by removing their
rules individually; positives remain without false positives for
comments, ordinary/raw strings and unrelated attributes. It retains tests
for aliases, whitespace, macros and every listed scalar function.
It is a conservative lexical guard, rather than type resolution; it does not inspect
transitive dependencies or code generated by build scripts. Changing providers
requires review.

`engine-api/tests/determinism.rs` executes thirteen valid inputs ten times:
Status::Ok, idempotent canonicalization, SHA-256 of the complete document and also
direct byte equality. It retains cantilever, inclined cantilever, one-DOF
modal, P-Delta, two-coupled-DOF modal and log-log/CQC spectrum; it adds
P-Delta, modal and spectrum with inclined geometry (coordinates 0,8x/0,6x),
including rotated P-Delta loads. Both P-Delta fixtures use
`options: {}` since MAM-582: pDelta is `Stable` according to
[ENG-BENCH-002 (PR #132)](../provenance/ENG-BENCH-002.md),
AISC 360-16 Comm. C2 cases 1 and 2, error ≤0.27% with tolerances 3% M / 5% Δ.
This justification comes from evidence supplied for the ticket;
the determinism suite checks repeatability rather than repeating those benchmarks.
`allow_experimental` remains in the schema for future Experimental methods.
Two frame3d inputs from the
same spatial frame are added: `frame3d-inclined-static` (linearStatic) and
`frame3d-inclined-modal` (six modes, nodal masses in all six DOFs of each free
node and X/Y/Z participation). The API requires one analysis per input.
The frame has three nodes (0,0,0), (2.4,1.8,1.3), (4.1,0.7,3.2), two members
inclined along all three axes and local z references (0.3,−0.4,1), (−0.6,1,0.2).
Iy=3 and Iz=5 avoid bending symmetry. The native test checks recovery
of the twelve local forces per member, six positive modes and that changing
orientations changes the mechanical results of both analyses.
They are variants of the project's own fixtures, without data from other engines.
Winkler was integrated in #99 and is present after the merge; these cases
do not cover that path. It has its own suite in engine-validation. The harness uses
the central scalar module and the guard passes in the 2026-10-15 rerun.

`frame3d-sparse-static` and `frame3d-sparse-modal` (MAM-67) use one frame of 24 nodes
and 120 free DOFs, enough for the sparse LDLᵀ and the sparse modes. Their files are in
`tests/fixtures/sparse/`.

`shell-wall-slab` (MAM-1055) is the published example with walls, a sloped slab, and a
frame: `fixtures/input/valid/shell-wall-slab.json`.

The native and cdylib wasm examples share those fourteen inputs and five
additional cases: scalar-trig, scalar-exp-log, scalar-powers-norm, load-rotation-bits
and scalar-sin-cos.
The latter compute SHA-256 directly from `f64::to_bits().to_be_bytes()`:
there is no JSON, tolerance or normalization hiding signed zeros or rounding.
They exercise all module functions, subnormals, small/large values,
trigonometric arguments up to 1e300, atan2 with signed zeros, extreme integer
exponents, and sin_cos through Beam2D::forces_to_global. The independent
scalar-sin-cos case directly uses engine_core::math::sin_cos and
hashes the (sine, cosine) pair for sixteen angles: signed zeros,
subnormals, binary64 neighbors of π/2 and arguments with magnitude up to 1e300.
The libm::sincos wrapper and its use when computing sine/cosine of the same
angle in the engine were already present in fccda4d; they are retained.
They include only finite results and check that the lists are nonempty.

Since ENG-CORE-005, hashes for comparison across targets are computed over `results/1` after
checking that `target` matches the Cargo target and removing only
that field. It is serialized again with `engine_api::canonical_json`, preserving
the output contract; JCS is not applied to results. `git_commit`,
`input_sha256` and all numerical fields remain in the comparison.
The ten-run native test still compares the bytes and hash of the
**complete document**, including `target`. The projection test rejects missing/incorrect
target and checks that all other fields are preserved.
`mamut_canon::sha256_hex` hashes received bytes without canonicalization;
the helpers decode its hex to the same 32 bytes as the previous ABI. Scalar cases
concatenate exactly the same big-endian bytes, without JSON.

C ABI: `fixture_count()`, `fixture_name_hash(index,word)`, `run_status(index)` and
`run_hash(index,word)`. Four big-endian u64 values form each SHA-256; each word
recomputes the case, without global mutable state. Node receives u64 as BigInt
and normalizes its sign. The script checks names/order, required coverage,
out-of-range ABI, zero imports, ten stable hashes and equality across targets;
it fails on the first difference. No wasm-bindgen, WASI, npm or network.

Local reproduction with Node (retain the already exported CARGO_TARGET_DIR):

```bash
export PATH=/home/box/.cargo/bin:$PATH
export CARGO_NET_OFFLINE=true
unset MAMUT_ENGINE_GIT_COMMIT # tabla reproducida con git_commit: null
cargo test --offline -p engine-linalg --test determinism_guard
cargo test --offline -p engine-api --test determinism
cargo build --offline -p engine-api --example determinism_wasm --target wasm32-unknown-unknown
cargo run --offline -p engine-api --example determinism_native > /tmp/eng-core-006-native-debug.txt
node scripts/check-determinism.mjs \
  "$CARGO_TARGET_DIR/wasm32-unknown-unknown/debug/examples/determinism_wasm.wasm" \
  /tmp/eng-core-006-native-debug.txt
cargo build --offline --release -p engine-api --example determinism_wasm --target wasm32-unknown-unknown
cargo run --offline --release -p engine-api --example determinism_native > /tmp/eng-core-006-native-release.txt
node scripts/check-determinism.mjs \
  "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/examples/determinism_wasm.wasm" \
  /tmp/eng-core-006-native-release.txt
cmp /tmp/eng-core-006-native-debug.txt /tmp/eng-core-006-native-release.txt
```

The scalar guard and all four engine-api determinism tests pass
in the reconciled tree; no checks are skipped to run the comparison across targets.

A toolchain with wasm32-unknown-unknown, provisioned dependencies and
Node with WebAssembly/BigInt is required. The comparison across targets supplements cargo test/check:
`cargo check` for wasm only compiles; it does not execute the analyses.

## Evidence and limits

Actual offline comparison across targets on 2026-10-15 for MAM-582, with the ongoing merge of
origin/main `00e2b48` (#134/MAM-581 and #132): Rust 1.99.0 (LLVM 23.1.1),
x86_64-unknown-linux-gnu versus wasm32-unknown-unknown in Node v22.19.0,
ordinary Cargo flags and unset MAMUT_ENGINE_GIT_COMMIT
(`git_commit: null`). CARGO_TARGET_DIR=/tmp/mam253-target is used.
**Debug and release: 16 matching native/wasm hashes, ten runs per case/target**;
for analyses only `target` is validated and excluded. `cmp` of native
outputs confirms the same 16 hashes across profiles. Local outputs and logs:
`/tmp/mam582-merge-evidence/`.

MAM-582 removes `options.allow_experimental: true` from the two P-Delta fixtures;
this changes their JCS `input_sha256` fingerprint, retained in the hashes used for comparison across targets.
The audit before this merge, against #103, checked that the three modified
fixtures (including the valid example) changed only `input_sha256` in
results/1 and recovered the #104 hashes. Current combined hashes
also include the MAM-581 (#134) report and convergence criterion.
The other fourteen hashes remain identical. The registry publishes `Stable`
and the justification from [ENG-BENCH-002 (PR #132)](../provenance/ENG-BENCH-002.md)
in capabilities/1, outside this suite.
The previous/new table and P-Delta fingerprints are in the
[MAM-582 note in ENG-CORE-006](../provenance/ENG-CORE-006.md#mam-582--pdelta-estable--2026-10-15).
Earlier #98/#103 and #104 evidence is retained in the
ENG-CORE-006 and ENG-CORE-005 logs, respectively.

The evidence covers eleven V1 analyses and five scalar bit cases; it does not
certify all inputs/architectures or intermediate solver bits.
Pinned libm removes the unspecified-precision std alternative for
transcendentals, but any new backend, libm version or flags require
rerunning the comparison across targets. On differences, record the exact input,
versions/flags, hashes and affected field/values; a numerical tolerance does not
replace bitwise equality.

MAM-581 (#134, after #103 in main 5d0139c): P-Delta results add
`residual_convergence_ratio` per iteration and stopping uses the per-DOF criterion with
a rounding floor. Only `pdelta` (980bf21b…56ca → f2cc535e…6740) and
`pdelta-inclined` (9b5a4584…a16b → 70825cf7…978b) change; the other 14 hashes remain identical.
Offline comparison across targets 2026-10-15 with stable, Node: 16 native=wasm cases in debug and release,
ten runs per case; debug/release `cmp` OK.

MAM-582 combined with MAM-581, before → after from main `00e2b48`:

| Case | Main (MAM-581) | Merge (MAM-581 + MAM-582) |
| --- | --- | --- |
| pdelta | `f2cc535ed32fb2ed071a3ed8048ebf53c2cd81083efe8ba528e5c95d8cf46740` | `d0f5475fbd1123cb33699ae7f6fc41828907629c0bb0ac55fe29561e8b9b2b53` |
| pdelta-inclined | `70825cf724a03f9b82f1fd21c76175645a78bc4fcaea648504a7bfc6fd3b978b` | `8ca08c230d5f8888a46bd60d7e5acf988267dab57d3da86a6ea3763304c3df06` |

The other 14 hashes are unchanged relative to main.

Near or above buckling, P-Delta may terminate with `unstable` or
`notConverged`: exit 4, without mechanical results; the convergence
report is retained. The test
[`pdelta_nonconvergence_and_instability_return_four_with_iteration_report`](../crates/engine-api/tests/dynamic.rs)
checks `notConverged` with P/Pcr=0,2 when limiting `max_iterations=1`
(one reported iteration and `cases: []`) and `unstable` with P/Pcr=1,2
(no iterations and `modes: []`), both with exit 4. The first case tests
the iteration limit rather than a threshold near buckling.

MAM-67, 2026-12-22: `frame3d-sparse-static` and `frame3d-sparse-modal` are added and the
other 16 hashes remain identical. Rust 1.99.0, Node v26.15.1: 18 native=wasm cases in
debug and release, ten runs per case; debug/release `cmp` OK.

MAM-1055, 2026-12-22: P-Delta results add the `pDelta` entry of `combinations`, with
gravity and lateral loads together. Only `pdelta` and `pdelta-inclined` change; the
other 16 hashes remain identical. Same versions and checks as MAM-67.

MAM-1055, 2026-12-22: `shell-wall-slab` is added and the other 18 hashes remain
identical. Same versions and checks as MAM-67, now with 19 cases.

MAM-1055, 2026-12-23: `time-history` is added and the other 19 hashes remain
identical. Same versions and checks as MAM-67, now with 20 cases.

MAM-1055, 2026-12-23: the base shear of a spectrum is the sum of the inertia, so that it
includes springs and elastic foundations; `spectrum-log-cqc` and `spectrum-inclined` change
in the last digit. `time-history` gains static loads, a spring, member histories, and the
instant of the peak. The other 17 hashes remain identical.

MAM-1055, 2026-12-23: `pushover-column` is added and the other 20 hashes remain
identical. Same versions and checks as MAM-67, now with 21 cases.

MAM-1055, 2026-12-23: `stories-building` is added, the first case with a warning because of
its diaphragms, and the other 21 hashes remain identical. Same versions and checks as
MAM-67, now with 22 cases.

MAM-1055, 2026-12-23: `area-loads` is added and the other 22 hashes remain identical. Same
versions and checks as MAM-67, now with 23 cases.

MAM-1055, 2026-12-23: the envelopes of a spectrum add member forces and the force on the
ground, so `spectrum-log-cqc` and `spectrum-inclined` change; their previous values only do in
the last digit. `spectrum-building` is added and the other 21 hashes remain identical. Same
versions and checks as MAM-67, now with 24 cases.

MAM-1055, 2026-12-23: `seismic-building` is added and the other 24 hashes remain identical.
Same versions and checks as MAM-67, now with 25 cases.

MAM-1055, 2026-12-23: `spectrum-torsion` is added, and `seismic-building` changes because its
input now amplifies the accidental torsion. The other 24 hashes remain identical. Same
versions and checks as MAM-67, now with 26 cases.

MAM-1055, 2026-12-23: `p-delta-combinations` is added. The other 26 hashes remain
identical. Same versions and checks as MAM-67, now with 27 cases.

MAM-1055, 2026-12-23: `member-parts` is added. The other 27 hashes remain
identical. Same versions and checks as MAM-67, now with 28 cases.

MAM-1055, 2026-12-23: `spectrum-gravity` is added. The envelopes of a spectrum add
the forces that act together in each story, so `spectrum-building` and `spectrum-torsion`
change. The static loads of `time-history` are solved once and then multiplied by their factor,
which changes its last digits. The other 25 hashes remain identical. Same versions and checks
as MAM-67, now with 29 cases.

MAM-1055, 2026-12-23: `concrete-sections` is added. The other 29 hashes remain identical.
Same versions and checks as MAM-67, now with 30 cases.

MAM-1055, 2026-12-23: `concrete-design` is added, and the results of `concrete-sections` have the
angle of the struts of each web. The other 29 hashes remain identical. Same versions and checks
as MAM-67, now with 31 cases.

MAM-1055, 2026-12-23: `concrete-reinforcement` is added. The other 31 hashes remain identical.
Same versions and checks as MAM-67, now with 32 cases.

MAM-1055, 2026-12-23: `concrete-capacity` is added. The other 32 hashes remain identical.
Same versions and checks as MAM-67, now with 33 cases.

MAM-1055, 2026-12-23: `concrete-walls` is added. The other 33 hashes remain identical.
Same versions and checks as MAM-67, now with 34 cases.

MAM-1055, 2026-12-23: `strips` is added. The other 34 hashes remain identical.
Same versions and checks as MAM-67, now with 35 cases.

MAM-1055, 2026-12-23: `concrete-trusses` is added, and `concrete-sections` has a truss with given
forces. The other 34 hashes remain identical.
Same versions and checks as MAM-67, now with 36 cases.

MAM-1055, 2026-12-24: `concrete-trusses` has nodes that the engine sizes, and slenderness. The other 35 hashes remain
identical.

MAM-1055, 2026-12-24: `concrete-slabs` is added. The other 36 hashes remain identical.
Same versions and checks as MAM-67, now with 37 cases.

MAM-1055, 2026-12-24: `concrete-slabs` has shear, service limits, bands over columns, and punching. The other 36
hashes remain identical. Same versions and checks as MAM-67, with 37 cases.

MAM-1055, 2026-12-24: `foundations` is added. The other 37 hashes remain identical.
Same versions and checks as MAM-67, now with 38 cases.

MAM-1055, 2026-12-24: `foundations` integrates an almost even pressure without losing digits, which changes its
rounding. The other 37 hashes remain identical.

MAM-1055, 2026-12-25: `combined-foundations` is added. `retaining-walls` is also added.
The other 38 hashes remain identical.
Same versions and checks as MAM-67, now with 40 cases.

MAM-1055, 2026-12-25: `connections`, `cable-network`, `power-lines`, `tanks`, `silos`, `gravity-dams`, `masonry`, `steel-members`, `steel-design`, `slopes`, `liquefaction`, `sheet-walls`, `site-response`, `piles`, `time-forces`, `harmonic`, `random-vibration`, `moving-loads`, `footfall`, `shell-triangles`, `shell-raft`, `shell-sections` are added. The other 40 hashes
remain identical. Same versions and checks as MAM-67, now with 67 cases.

MAM-1055, 2026-12-31: `concrete-slabs` has the deflections of a slab that cracks, creeps, and shrinks. The other
hashes remain identical.

MAM-1055, 2026-12-31: the rounds of a slab that cracks go back when they move away, which changes the cracks of
`concrete-slabs` by up to 1.4e-4. The shrinkage now shortens the bars, which changes the rounding of
`concrete-reinforcement`: 4e-7 of a deflection of 4e-18 m. The other hashes remain identical.

MAM-1055, 2027-01-01: new cases `masonry-confinement` and, later, `masonry-shared-ties` and
`nonlinear-history-states`. The other hashes remain identical.

MAM-1055, 2027-01-01: faster bars with hinges solve the same equations in another order, which changes the rounding
and, within the tolerance of the iteration, the results of `nonlinear-history`, `nonlinear-history-states`,
`pushover-angle`, `pushover-building`, `pushover-hinges`, and `pushover-space`: up to 8.0e-10 of the greatest value.
The other hashes remain identical.

MAM-1055, 2027-01-01: new case `strap-corner`. The other hashes remain identical.

MAM-1055, 2027-01-01: new case `nonlinear-history-damping`. `nonlinear-history-states` changes because it
now has `first_turn`. The other hashes remain identical.

MAM-1055, 2027-01-01: new case `masonry-infill-push`. The other hashes remain identical.

MAM-1055, 2027-01-01: new cases `semi-rigid-node` and `buckling-thin-walled`. The other hashes remain
identical.

MAM-1055, 2027-01-01: new case `masonry-shared-spectrum`. The other hashes remain identical.

MAM-1055, 2027-01-01: a group of piles on curves finds its balance by Newton, which changes `piles` and
`pile-foundations` within the tolerance of the iteration before: up to 5.1e-8 m of a settlement of 1.24 mm.
In one pile of `pile-foundations` another section governs, with the same utilization to 4e-9. The other
hashes remain identical.

SHA-256 for comparison across targets (analyses without `target`; complete scalar bits), identical in
native/wasm and debug/release:

<!-- | Entrada / caso de bits | Hash | -->
| Input / bit case | Hash |
| --- | --- |
| cantilever | `dc3e62defc8012b55ceba0108b76930bc73f9d805329f272631233d80a1ea153` |
| inclined-cantilever | `d28509b76b283de84be528b593295c2fc735c62aa222c53d8374bcfb256a2492` |
| modal-1dof | `bf52691f1eafd4c963e6f3947b141d8210faace668533b5673343d1926073da3` |
| pdelta | `dfda50d4295783eeb957d8900643d092b8294093cc17d63703e5e91cf771005b` |
| modal-coupled | `5e7f69005b39e8f4e93189aef46895770b5d1c1d4fe99d14d95b9a6ea9d8a86b` |
| spectrum-log-cqc | `44a40ebe0fd83abb8c4f7fab639c7ab1bffae255f652245f1c902aa30af0bad0` |
| pdelta-inclined | `f93aec8187727716b2b5ae87f6c4d6c0d5eedb717e9ec853a20eac25c90e926e` |
| modal-inclined | `d0ba8d1aefa2287fa6f7c2361864958aba0b1db89d68ec6e39583bf0d20913d7` |
| spectrum-inclined | `59bf8b49bb2de998556ffb9b2dbd8193801667d02bc77d7ca573319b57b86ddd` |
| frame3d-inclined-static | `44e60765807c2dd654fb3f018cc11993c510d61f86da737cc29387e96c2c8da1` |
| frame3d-inclined-modal | `c74d3acbdd2299dc4a7b2ed99223e31f78d7bcf304057c1ae2400e1188816d53` |
| frame3d-sparse-static | `5f0bfd2eb0b86e4e76a8e2d3241143c4d77f61c57c9d1a89f7f3db91b3702f11` |
| frame3d-sparse-modal | `0969bafaa4bc1e7e6eb5a8baf1c1de25fb0f679f563e70d6091b82bbd947a0d4` |
| shell-wall-slab | `0c5aecd7f734bb7f2ca75a29b599f364ac4e251d4a2b8c165acd8e9cfc6a4779` |
| time-history | `8a6afb8220a6eb2fe96e3abe9731ea5bee3071323f400f6588558d68dc35c7c8` |
| pushover-column | `72f7234fa4a63878edf3df947234836807cc474d41ec09b31f6cf13add50290f` |
| stories-building | `33967f8a0d2e1b29fa105ae873d58fb319100be4f3e2d867cff2565c79c913b5` |
| area-loads | `ad369f001884f96526271bb577c30f7642145b28fa3c14920ea5aec910851253` |
| spectrum-building | `22d19e4d2fbaa2592a1f22cbe2c0aace1010bbb0beb5bff6b71bee17facbc5f5` |
| seismic-building | `75bdd1eec281f7e8578a704f5c59df1abd98e18e716825e998f532285a2b92ea` |
| spectrum-torsion | `7df31369cc640d61146372ff1a463e8e7ed1a3cdf627bbaa6833b9edd0dc35d8` |
| p-delta-combinations | `44a2e0f7d2d08d6ecd0768e52455d0ac1457af45ee7ff438aab102c8fdd3035e` |
| member-parts | `5892f0a552b4fc5455c8a5a63eab6c0dbdc4627b78f4a21103979551145916ff` |
| spectrum-gravity | `cf26fa8934f54a38c186fa362d1451ad2ad1d9bce3eed5c7293cdf6cb49a2968` |
| concrete-sections | `c5ab5f3c115377cc01fffe3249a8c14276bdebefc430770a1c2c31b036bbb927` |
| concrete-design | `f618a374fd11b316f108a8f8b03dc1f13e1a2335e004ef4a38fbbdd4fc81005b` |
| concrete-reinforcement | `6464ae13ce043592b73869d2d1f21c8fde4b83c844c85345d5804f5c15aa7d66` |
| concrete-capacity | `d38f317a7b640ff4a4c3071ad71a19f55997eabeddb8037ee9960cbfad3a8cec` |
| concrete-walls | `912f30105b4ac6a16ed5fc2772fe484f68241665af9602ec4ac6584c36cec225` |
| strips | `ec9c75a8c83bce0413344d82ee4b6e91c28ecfa3312ae4a54ce2a49b73f4b233` |
| concrete-trusses | `23c3f609a893942c8850a129699031f49bebc37995ff7e6254d16dcda47a6617` |
| concrete-slabs | `b4596e01003c871c783e37012814cefd6cbec2a922a1975677a1c52ccaeeefac` |
| foundations | `7aecc4da0e120110ef05b10432f65ab90949128597b8d89b53d8c56ab4de1289` |
| combined-foundations | `ee3c9267a11dbcdc315a9249f47bf18035ed1082bb427d5f03e9ab88990383a7` |
| retaining-walls | `dfcecf0a1df77c9e04c2d5707d67b3419b723035145039e5ceb94efb4fe943ca` |
| connections | `179f5934edaf2f53f64a3e3e88721434e5f29b9970109eb51893c2fba018559a` |
| cable-network | `e4bc096bb8b0d86f3c1bf425baac187501cb7d20e8a6fce0d4a1acb8411b8204` |
| power-lines | `d658f661e01cf31a23494f244cf19f74f332865aa0cb755c26a3a823f0f188e9` |
| tanks | `57d8f142c839a57294341287e4dc8a640a3c77a3c332a1f0d063d2af47f63c3c` |
| silos | `4bbfe0b2b48f4be33431c1c3e060533c905cef0679da0f320da19fb345b6e7d8` |
| gravity-dams | `a58d9940d804c394f3ecdbbb890406463f3bad88496dd3d76f48c05acad9a30c` |
| masonry | `09cd555b1f3f1524f0e4f919b21d722f1e3bd242028b74ec0987b90ac379d74a` |
| steel-members | `f87226a145401cced28a70437d65f10cfb5648df8fcb5f34e04b88042c7792a3` |
| steel-design | `ec5d66a65914ab48fa51bed6482c7ed95b87c44daf7eda5d351d52c207e1d78e` |
| slopes | `61b61ca979b8510010eb3bd1d9f8f6430dba5c2aef5f41c3d139c01f97906d60` |
| liquefaction | `0f07d727bdb34de92f538489801c875b49e78cd06976dc52908b9fca51b04054` |
| sheet-walls | `03e6bc0f5eccf14d312fc7edb12d412c1311f98cc30f898d0128f3ca30a43e6f` |
| site-response | `c994bf45c4fa774dcb70f969d3dfc3daa5652dd7d8a68e32e0858ed10bb6d45e` |
| piles | `71c94e832acfe91f82145a05e9f48c8dd298ba6e816dc2219a094c0db2430d39` |
| time-forces | `6a34b047603048b57ee832fb75e53dee49415a6b6991b87dc53719de90b85a01` |
| harmonic | `6f2ade16db51f0fb6ae2f280c1bb6614f7a07b6796695f0fd07e41c1689e8e1c` |
| random-vibration | `33789774674b935dd59c0a56f942549919e6bfa9bce7c8b05e9c78be973443e8` |
| moving-loads | `d83fd2a1d39e801ecec5b89aad450c2712cec61e0d1323ccb66d7051efa029ff` |
| footfall | `7962cb5dbdbabcdfa412c3f8d769b6edbbc5c32e189638d82f5f5259c2b994c2` |
| shell-triangles | `87f871a0b7b198560c025c9b7cc2f20dfa0cd63460b3f68bea9a7fba38acf338` |
| shell-raft | `3b46853466ae031b89e5185418be7a710fe229d295cd9f9c7907c27fb3e263d5` |
| shell-sections | `8dec9a526a7cd5ffc0c158020cec7738a431d36c1f2297ef6040aa80122685f2` |
| scalar-trig | `99dd07ae2d88c8d218ab3b7c029b87c23cb3c7b952164f1327ffe46c7b7a7667` |
| scalar-exp-log | `aabcfc5827b7eb9c7ad318f728959f09f54ff44d20aa596d09ef41d2656e3ceb` |
| scalar-powers-norm | `63ce475e83d8fdbf276556f7481f68f03e62026131ae83d349d4409a0cd52b2c` |
| load-rotation-bits | `1fbb21074fd7d82ef12b3a7de12bba2191cb9cbd42067f1454f2222a3533d341` |
| scalar-sin-cos | `b01bfda9f708e6cb7aa4ff9922480b6d26db245e0da1ae4c4b9694bfa555cf7a` |
| pile-foundations | `ae3e60a4edde420f82e687a8ad9ace4055e4f2a758dc266531680f06f95270e7` |
| tower-foundations | `4a0ab085bbb9ebabd494daa79ebd80377094199b67da68a04dbf8b3742b13cd2` |
| solids | `a1d66c5e285108589f7d8d3ab7b9d09fb34ae07251a85ec617e45b06f9e1c5aa` |
| raft | `8281bacf4859f09ea6e1aeb8217b1617b2a2c98f53d6caaa66f6d83edc03b0cb` |
| slab-uplift | `c4e17c0158252e984e9eb7c5ec8bbf5f656fec4bae7a067dc3981e1f9e16da1a` |
| pushover-space | `b905ec849d0387372ac86f066515287c47aac92a0f685960a22ee07622e1cffe` |
| pushover-hinges | `bf39e85dca8bdadee26a6d7c8dff9d5cb6cce18c8aee8f60679a40fe947faba0` |
| pushover-building | `d9edbf8e416a31c2be779fd76f30f55395572c8abdf712c2de170e618a774f48` |
| pushover-wall | `a546cd62abab1427c7fb0c3efccf12de0336fe3d0ab6f88df474b34a27315383` |
| nonlinear-history | `337c0e25b301370266ef7217cbbf43de06273ff00ded76f3989842f51bb809bb` |
| isolated-building | `d5127ed796cde4bb67b0296dbcdde72435689f4c8ad2a96fe34887bc4b185ec2` |
| load-envelopes | `c1245150cdcbd24f24032ff0b72fdc5287d836d51dba23ecea2f73de3045f26d` |
| connection-design | `01c592f499804224d61522890edf22ed22e2ca79ed96b0512d9c671e7f0a2f00` |
| semi-rigid | `7eff050adc01b203748b31b4f8fb73c14f5f4927704b4b90dc637c08c070c99f` |
| masonry-design | `3285ea5a94b0ee19b2e90ecc99c0abfd41931fd6992ea6361cd99c49b437b1d0` |
| staged-construction | `2da548236e5a9b8b19f694c328d32e1b0272f14c53cde1907830ab0e7d3e8394` |
| composite-sections | `0ad86560185659c2ae1dff279dcce612d4c298e67c7d1923116fe160c5164da3` |
| composite-beams | `2b6edd99ac290136eff7caf9ddc9fafc2ce6ffba7e8d0f7412d8e848d86d4357` |
| prestressed-design | `84ae1113c863661552db54d7f98d61b6ee48d989b6e4da29290953ddfdaae97a` |
| staged-second-order | `cd7ca9c66fbf7000706205837e12b61266f748c5b21d71a9c5b62a94eb6c6da7` |
| slender-steel-sections | `d5ab14da97c4f02bf8a79038a106f0e327ff60c44c6679782b7eae627389da94` |
| gravity-walls | `34d1310c474fd2655696a30c362e36419a824091134a0ce30ce937266a707ec4` |
| base-plate-anchorage | `61482af4f55fa462668735aaa6e1c031a76e571eaef5743ce8f179221a0f7e7f` |
| steel-connections | `63045e9370ccc7a28ffe7fd4ea081eb310d9352593a2e7618843619188e82c7b` |
| steel-connection-paths | `3bfe09d1cdcd1384c633849ecc715e7661a16b83c2ae207d7cba51a8556b0cc7` |
| earth-dam | `4f9ac04ca0ade2bb67738ad78f4021ca6b14d6ed9fa585745cea63562dd12ed6` |
| reinforced-slopes | `6769128c9bb32a68031086fb5b188e1e852ae91d071151e0e23f23cfe1cab808` |
| member-beds | `7c38d03fdcaf1f3e10209ed6d2901c765ec028461fba0f78bb8febc89219f95a` |
| footings | `a9c931f4ea772d33692273201175081351b5aa1bf566a1641b25f80743053458` |
| case-settlements | `466887503b39ee4740925b973f60bdfe6f2b15273454f38325c0c7e4c3d2bf7d` |
| concrete-stations | `7243649e1da76835e73c186c23713b8290628d4b18bb84449252066b571c391c` |
| profile-properties | `4a9e456c8241f3ca0cdd2ebcebb0f3d410326995a0b2125d455e1ba5e995d293` |
| rigid-links | `c84a8552cf29b1674ce032abcc625455c498c48a22021d177c972608144edd93` |
| record-spectrum | `43db2a35331382deba3d2a1af0cb78ac19f5f6883c8c636c90eadd08403836e6` |
| pushover-angle | `cae0cf738799c096d48236ebf5ec37fb7490d767ef50492383d2297a34335b82` |
| pushover-law-strains | `c13a921868a5d293d8321754c9d7e81921cda0398b4d60dd91c07de57ec565ca` |
| soil-tests | `81c23af42b692ab46ce6af2b8714dd62cc5d241de118c83701b39776831055c0` |
| pile-buckling | `c691ad0fc21125a633e5f9f63b32c237911275dd9365d9838746897af8a63db7` |
| ground-improvement | `6131479463761ad66cac301d9f844688be733e11836a6c08d880103a27297e6b` |
| soil-structure | `8be26b4669134f82e3cb710ba821539c091b518b064f95ba9e93f19356eb1461` |
| base-springs | `194514bdcbe82389df90a9a5deddce8a79caab23a18157acd2f002314f3fe88d` |
| vertical-drains | `d0a805e10b72ac1f3ac6800592ca95a67b13c03e15bd175fd58fae03f3278f05` |
| edge-moments | `0ecf5f73d10ffa0eee7fd6bba580004275cf4941454b63404894350182af21e5` |
| staged-ties | `15b7987ce82bf945bb5440e14b910606496d3844abc1f54cf05e1909921dafb4` |
| one-document | `edbe40af6e3234b9610e1d0c05c795656ac98e4df4cb3f61f331af2897c88369` |
| steel-connection-details | `a866d4b5a75ebb66d53664cb029ff3effc82bd3a5724b0bdb04317403d4823d0` |
| sheet-walls-clay | `9288050a253411aaa2dff8fc2ffbd8398ac3ac977de5022891b21d5d31fd5232` |
| soil-data-origins | `6705ba27d02a51b236be46d611122aa86e6604768abccd0b287503b5426ceb90` |
| typed-passive | `bb7a41cf82ade7c633c07c5170137bc6ab0370e74c037ac2c2f273e7bb9f42fd` |
| anchored-bars | `c31d9eb2b169069fb8cea140bf68c2930ddce9e34b1bee576215624969d0e2a1` |
| chosen-cuts | `56e0b9d8efe062ffb4cc40d3f11f0e6c64608e0d4bb34fcd5f31ae1fa44c9848` |
| masonry-confinement | `c25af7ad7e72bc472f1b98aa3a286156810ef8cdaa9a6977faff0264adafc540` |
| masonry-shared-ties | `a7477d65896af23db0c0ece16ce0fb4b2d97ac3fdff85ff743d6a13aab4c49d4` |
| nonlinear-history-states | `8b0ae6e869e844089b0a69700dd6a462c1d82226e9ca85ab5a21ff7a50f27eeb` |
| strap-corner | `a16154d6e1adc2ad521b4ae1f8fd8928d420119846f6d9604de6d8485dd5f750` |
| nonlinear-history-damping | `1984c5e43cfab5d01d80c49dcdf9a828e1164481b147339b749f0876aa6e52ec` |
| masonry-infill-push | `83c25b1740e5f96a4d82760a0f8c1ca4c9466a65917ce8346c24f8da37d73fe1` |
| buckling-thin-walled | `f732f9f5841891f70f6e308407eae4fa6c8a8c4dd6b141c55bd4e1b55e287811` |
| semi-rigid-node | `8bf84c760924b00a6bd82b5a3d8cfe6be6aba249c0721f8d6df2cc828884303a` |
| masonry-shared-spectrum | `acd4ea479abbecb6b628ee38ca62494c27da64eecc517ef830a07c39622c5775` |

The hashes record this version of the contract, engine and cases; legitimate changes
may alter them. The table is the reproducible reference; tests compare
executions, without freezing hashes as goldens in code.
