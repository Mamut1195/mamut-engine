# Clean-room log · ENG-DOC-MAM-1055

- Ticket / PR: MAM-1055, manual, course and comparison notebook
  (`bindings/python/notebooks/manual.ipynb` and `comparacion/`).
- Author: Claude agent (Claude Agent SDK, model claude-opus-5-6), 2026-12-24.
- Role: comparison operator and author of documentation. No engine code, schema,
  method specification or engine fixture was written in this session.
- Contract implemented: none. The notebook only calls the public Python API.
- Permission: on 2026-12-24 Jonathan allowed running OpenSees, OpenSeesPy, Stabileo
  and other open-source programs to compare results and times. Reading, copying or
  translating their source code into the engine stayed prohibited.
- Third-party code copied: none. No program, binary or file of another program is in
  this repository or in the dependencies of the package.

## Programs run

All were installed under `/tmp`, outside the repository.

Their versions and licenses are in `comparacion/programas.csv`, the folder reserved for data
of other programs. How each one was obtained:

- OpenSeesPy: package `openseespy` from PyPI.
- PyNite: package `PyNiteFEA` from PyPI.
- Frame3DD: the Linux executable tracked in its own repository, `build/linux/frame3dd`. It was
  already compiled; **nothing was compiled here**. SHA-256:
  `ddc4dcb0a86819865ffe39fad9845a31b2a2d390a519817a9384621a02094787`.
- Stabileo: `stabileo-engine`, a third-party npm package with WebAssembly, because Stabileo
  publishes no binaries.

## Source code that was opened

**One source file of another program was opened.** To learn the names of the output
files of Frame3DD, the session downloaded
`https://hpgavin.github.io/frame3dd/matlab/frame_3dd.m`, its Matlab interface, and
printed the first 20 lines that match `IOdata`, `_out` or `system`. It is the code that
calls the executable, not the solver. Nothing was copied from it.

The Frame3DD repository was cloned to obtain the executable, so its C source was on
disk. The access times of its `.c` and `.h` files show no read. The command log of the
session shows no other source file opened.

These files are not solver source, but they are inside a program's package or
repository, and `docs/CLEAN_ROOM.md` §5 lists the contents of `node_modules/stabileo-*`:

- `stabileo-engine`: `README.md`, `LICENSE`, `package.json` and the type declarations
  `dist/index.d.ts`, read to build the input.
- Frame3DD: `README`, `LICENSE` and the example input `examples/exE.3dd`.
- PyNite: signatures and docstrings, through `inspect`.

§3 says that whoever has viewed prohibited code must not write specifications, fixtures
or code for any method. This session did not, and should not be reused for that unless
Jonathan decides otherwise.

## Second session, 2026-12-26: split into eleven notebooks

- Author: Claude agent (Claude Agent SDK, model claude-opus-5-6). Same role: documentation and
  comparison. The engine, its schemas, and its fixtures were not changed.
- New subjects: walls, slabs, slender columns, deflections, struts and ties, a complete building,
  hinges, cracked walls, performance point, nonlinear history, isolators, FNA, steel, connections,
  composite beams, masonry, shared footings, rafts, retaining walls, piles, slopes, liquefaction,
  sheet walls, site response, tanks, silos, dams, cables, power lines, solids, stages, prestress,
  footfall, and moving loads.
- New comparisons, with OpenSeesPy only: frames of fibers, a wall that cracks, and an isolated
  building. **No source code of another program was opened in this session.** The behaviour of the
  bearing element of OpenSees was found by running it with one bearing: with an imposed rotation of
  its upper node it gives no horizontal force. What was used of its input came from running it and
  from general knowledge of its documented commands.
- Equivalence of the fiber members: seven Lobatto sections and the stretch of the descending branch
  of concrete, both described in `ENG-ELM-016.md`, are given to OpenSees as input.
- Measurements: every stored result and time of the open programs was measured again on
  2026-12-26, 16:55 to 17:29 UTC, in one run of `comparacion/medir.py` on one machine. Cases that
  overlapped with other processes were repeated; `load` and `other_cores` in `resultados.csv`
  record the conditions of each one. The engine was that of `43185cea`. `muro_fisurado`, the three
  `aislado_*`, and the three `fibras_*` were measured again that day, about 18:11 to 18:17 UTC, with
  that of `3b9585a3`.
- Published values read: factor 1.00 of the ACADS problem 1(a), from
  `https://opengeorock.org/docs/verification/slope-benchmarks.html`; the original report was not
  read. Equations of Youd et al. (2001), from the copy linked in notebook 7.
- Own derivations: the hand solutions in the cells of notebooks 3 to 8, each with its formula.

## Manuals and published documents read

- Frame3DD user manual, `https://hpgavin.github.io/frame3dd/web/Frame3DD-manual.html`.
- Stabileo, `docs/SOLVER_REFERENCE.md` of its repository (first 150 lines).
- CSI, SAP2000 verification problems 1-018, 1-019, 1-021, 1-022, 1-024, 2-005 and 2-006,
  and ETABS verification examples 6 and 7.
- Seismosoft, *SeismoStruct 2025 Verification Report*.
- ENERCALC, *ENERCALC 3D Verifications*.

The address of each published value is in the `source` column of
`comparacion/resultados.csv`.

## Own derivations

The hand checks are written in the cells of the notebook, next to the engine result, with
their formula: direct stiffness, Euler and beam-column solutions, Navier series,
Timoshenko wall, modal superposition with SRSS and CQC, resonant oscillator, plastic
hinge, moment-curvature, rectangular block with displaced concrete, truss for shear,
Meyerhof, Boussinesq and Terzaghi consolidation.

## Validation

The notebook does not validate any method. Agreement with another program is not used as
an expected value in any engine test or fixture. The checks of the notebooks compare with
closed forms and, for two models, with values published by CSI.

- Declaration: this session opened the Frame3DD Matlab interface file named above and the
  package files listed above. It opened no other source code of OpenSees, Frame3DD,
  Stabileo, PyNite or derivatives, as far as its command log shows.
