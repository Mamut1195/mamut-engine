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
an expected value in any engine test or fixture. The checks of the notebook compare with
closed forms and, for two models, with values published by CSI.

- Declaration: this session opened the Frame3DD Matlab interface file named above and the
  package files listed above. It opened no other source code of OpenSees, Frame3DD,
  Stabileo, PyNite or derivatives, as far as its command log shows.
