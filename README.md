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
linearStatic, pDelta, modal and responseSpectrum with canonical results/1 output,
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
| Material and section laws | `engine-laws` |
| Soil profiles and consolidation | `engine-geo` |
| Assembly and supports | `engine-model`, `engine-assembly`, `engine-loads` |
| Static, modal, spectrum, P-Delta, buckling | `engine-analysis` |
| Everything, with JSON input and output | `engine-api` |

**Python, the whole engine.** It takes the `engine-input/1` document as a `dict` or
JSON. Building from Git needs Rust. Individual parts cannot be imported from Python yet.

```bash
pip install "mamut-engine @ git+https://github.com/Mamut1195/mamut-engine@<commit>#subdirectory=bindings/python"
```
