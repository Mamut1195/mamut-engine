# Engine clean-room protocol (ENG-GOV-002)

- **Version:** 0.1 (draft for Jonathan's approval)
- **Ticket:** ENG-GOV-002 · **Depends on:** ENG-GOV-001
- **Project name:** provisional (final name UNKNOWN)
- **Notice:** this document is an operational protocol, not legal advice. The legal notice and licensing position reside only in Notion (ENG-GOV-004). Items marked **PENDING** require a decision or external review.

## 1. Objective

To ensure that every line of the engine can be traced to a permitted source (book, paper or a derivation of one's own), with written evidence. The engine is written from scratch in Rust.

## 2. Golden rule

Anyone writing engine code or specifications **must not open** the source code of OpenSees, Frame3DD, Stabileo or any derivative. Anyone may **run** those programs, and other open-source ones, to compare results and times (models in, numbers out), under §5.1 and §8. Seeing their results does not bar anyone from writing engine code.

## 3. Roles

| Role | May view | Must not view | Duties |
|---|---|---|---|
| **Specifier** (person or AI) | Permitted sources (§4), Rust contracts | Code of OpenSees, Frame3DD, Stabileo and the paths in §5 | Writes the method specification (equations and citations) and the benchmark fixtures |
| **Implementer** (person or AI) | Rust contract, method specification, method template, fixtures, log | The same as the specifier, and other FEM engines without permissive licensing | Implements in Rust and makes conformance checks and benchmarks pass |
| **Comparison operator** (person or AI) | The installed programs, their user manuals and API documentation, and their results | The source code of those programs | Runs other programs as black boxes and compares them with the engine, under §5.1 |
| **Auditor** | Everything, only for comparison | — | Runs code similarity checks and reviews logs. Never writes engine code or tells the implementer “how OpenSees does it” |

The comparison operator may also be the specifier or implementer. The same person or session must not combine the auditor role with the specifier or implementer roles for the same method. Anyone who has viewed prohibited code or paths (§5) must not write specifications, fixtures or code for any method; they may only act as an auditor or comparison operator. Moving from auditor to specifier requires a new, clean session, recorded in the log.

## 4. Permitted sources

- Theory, equations and algorithms in prose or pseudocode: textbooks, papers and published reports. Papers by OpenSees authors are permitted: they are published science; it is the code that is prohibited.
- Derivations of one's own, documented in the method specification.
- Documentation (not code) of dependencies with a verified permissive license.
- Closed-form solutions and published examples, cited in each fixture.
- Reference books: the canonical list is in Notion (`02_PROTOCOLO_CLEAN_ROOM`, §3). **PENDING:** decide whether to copy it to the repository.
- Code listings from books must not be copied unless their license permits it and it is recorded.
- Copyrighted documents (e.g. API RP 2GEO): a lawful copy is obtained, equations are implemented, text is not copied (**PENDING** ENG-GOV-004).
  - **ENG-GOV-004 waiver limited to API RP 2GEO in ENG-GEO-004 (MAM-45).** On 2026-10-20 Jonathan (via J0) confirmed that his copy of API RP 2GEO, 1st edition (2011) with Addendum 1 (2014), is lawful, authorized implementing the t-z and Q-z curves from §8.4.2 (Fig. 2, Table 2) and §8.4.3 (Fig. 3) in our own code, citing section, figure and table, without copying text or figures, including the numerical vertices that define the curves, as code constants, and waived the ENG-GOV-004 memo **only** for this use. The waiver does not cover other sections of API RP 2GEO, other tickets or other copyrighted documents; the PDF must not enter any repository. Evidence: `provenance/ENG-GEO-004.md`; Jonathan's merge of this change constitutes his direct approval (§5.1).
- Third-party code under permissive licenses: by default, it is not copied. Copying a fragment requires Jonathan's approval, an entry in `THIRD_PARTY_NOTICES` and a note in the log.
- Linear algebra dependencies: only with a permissive license accepted by `cargo-deny` (ENG-GOV-005).

## 5. Prohibited sources and paths (must not be opened)

This section is about **source code**. Installing and running these programs, and reading their user manuals to build models, is permitted under §5.1.

- The `OpenSees/OpenSees` repository, its forks and derivatives (Xara, OpenSeesPy, Tessera, `openseesjs`…), its developer wiki and source code fragments in forums.
- Frame3DD source code.
- `lambdaclass/stabileo` (crate `dedaliano-engine`) and the contents of `node_modules/stabileo-*`.
- Within MAMUT: `mamut-structures/src/stabileo-adapter`, `motor-fem/engine`, `/workspace/opensees-web/spike/` and the part of `motor-geo` that uses groundhog.
- Other engines with GPL, LGPL, AGPL or unknown licenses, or no license (CalculiX, code_aster, OOFEM, carapace, anaStruct). Kratos only with approval.
- Numerical linear algebra libraries whose code must not be consulted or copied: LAPACK, Eigen, faer and nalgebra (prose/theory only; dependencies are governed by ENG-GOV-005).
- The OpenSees command manual **as a specification**: it does not define our format or names. It may be read to build comparison models (§5.1).
- Code listings by Davis (*Direct Methods for Sparse Linear Systems*, CSparse): the prose is read, the code is not copied.

The machine-readable list will reside in `clean-room/forbidden_paths.txt` and `clean-room/forbidden_identifiers.txt` (**PENDING**, to be created under ENG-GOV-005, which consumes them in CI).

### 5.1 Running other programs to compare — approved

Approval record: on 2026-12-24 Jonathan (Mamut1195) gave permission to run OpenSees, Stabileo and other open-source programs and asked to remove the rule that prevented it. His merge of this change records the approval. It replaces the earlier exception (ENG-BENCH-001, PR #74 and #178), which kept those runs in the private repository `mamut-engine-oracles`, limited them to one operator and permanently barred anyone who saw the results from working on the method.

Permitted, for any person or agent:

- Install and run OpenSees, OpenSeesPy, Frame3DD, Stabileo and other open-source programs, in an environment outside the repository.
- Read their user manuals and API documentation, and write models for them.
- Publish the comparison: models, results, times and differences, including the cases where the engine is slower or differs.

Conditions:

- Read the license of each program before using it, and record its name, version and license next to the results.
- Models and results of other programs live only in `bindings/python/notebooks/comparacion/`. `clean-room/check.sh` still rejects them elsewhere, so they cannot reach fixtures, method logs or the engine by accident.
- The programs, their binaries and their source code are never copied into this repository, linked, packaged or declared as a dependency of the engine. The engine's CI does not need them.
- Their source code is not opened, copied or translated (§5).
- A difference is a reason to investigate. The correction comes from a permitted source (§4) or a derivation of one's own, and its log says that the comparison revealed the problem. Constants, tolerances and default values are never tuned to match another program.
- Agreement with another program does not validate a method, and the expected values of tests and fixtures do not come from it (§8).

## 6. Own names and format

- Own JSON format (`mamut.engine.model/1`); no Tcl commands or script structure.
- OpenSees identifiers must not appear in schemas, CLI, MCP or `kind`. Initial list:
  - Commands: `geomTransf`, `uniaxialMaterial`, `nDMaterial`, `eleLoad`, `timeSeries`, `fix`, `equalDOF`, `rigidDiaphragm`, `recorder`, `numberer`, `integrator`, `algorithm`, `analyze`.
  - Elements: `elasticBeamColumn`, `dispBeamColumn`, `forceBeamColumn`, `zeroLength`.
  - Materials: `Steel01`, `Steel02`, `Concrete01`, `Concrete02`, `PySimple1`, `TzSimple1`, `QzSimple1`, `PressureDependMultiYield`.
  - Solvers: `ProfileSPD`, `BandGeneral`, `UmfPack`, `LoadControl`, `DisplacementControl`.
- Models are named by author and physics: `steel.menegotto_pinto`, `concrete.kent_park`, `py.matlock_soft_clay`, `py.reese_sand`.
- Importing `.tcl`/`.py` or exporting scripts to OpenSees: not planned before the ENG-GOV-004 memo (**PENDING**).

## 7. Provenance record

For each ticket, `provenance/ENG-XXX.md` based on `provenance/TEMPLATE.md`. CI (ENG-GOV-005, under development) will reject a PR that touches `crates/` without a log; until it is active and protected, the author checks this manually.

The author completes and signs the log. No second person has to sign it: Jonathan removed that requirement on 2026-12-22, and his merge of this change records the approval. "Clean-room reviewer: PENDING" lines in earlier logs and method specifications no longer block a merge or a method status. That change left the rest of the protocol as it was, including the source prohibitions (§5) and the similarity audit before each release (§9).

## 8. Verification against free oracles

- **Engine validation (in this repository):** analytical solutions and examples published in books or other permitted sources (§4), versioned as fixtures with `source` and a citation; never outputs from OpenSees, Frame3DD or Stabileo.
- **Supplementary comparison:** other programs run as black boxes, under §5.1. It is not a code, CI or release dependency of the engine.
- No method is deemed validated by this comparison.

## 9. Similarity audit

Before each release, the auditor compares the engine code with OpenSees, Frame3DD and Stabileo using a similarity tool and manually reviews flagged cases. Tool and threshold: **PENDING**. The result is archived in a private repository.

## 10. AI agent sessions

- Each implementation session starts with a clean context, in a checkout that contains no prohibited paths.
- Agents that have already viewed OpenSees/Stabileo code (e.g. the one from the 2026-10-07 spike) must not implement the engine.
- A model may have seen code during training: this is mitigated by §9; a lawyer assesses the residual risk (legal review **PENDING**).
- Record the agent and model used in the log.
- **Codex always runs without network access and without a web tool, both as author and as reviewer** (incident recorded in `provenance/ENG-GOV-002.md`). The sandbox only restricts the shell; the model's web tool is independent. With `codex-cli 0.162.0`, both must be disabled:
  - In `~/.codex/config.toml`: `web_search = "disabled"`, `[sandbox_workspace_write] network_access = false` and `[features] apps = false`.
  - On the command line, always: `codex exec -c web_search=disabled -c sandbox_workspace_write.network_access=false --disable apps …`. `web_search=disabled` alone is not enough (verified: the session was still opening pages); with `--disable apps` the session has no web tool and the shell continues to work.
  - Reviewers use `-s read-only` and authors use `-s workspace-write`, both with the above. `--search` must not be used.
  - Before trusting a new session, check that it has no web tool (e.g. ask it to open `https://example.com`: it must respond that it cannot).
- **OpenCode (reviewer) follows the same rule:** it is invoked non-interactively (`opencode run … </dev/null`), only on local checkout files (diff and method specification), without asking it to open URLs and with restricted permissions in its configuration: `"permission": {"webfetch": "deny", "websearch": "deny", "edit": "deny", "bash": "deny"}` (alternative: a strict bash allowlist with only `git diff`, `git show`, `git log`, `rg` and `ls`; nothing that executes code: no `python`, `node`, `curl`, `wget` or `cargo`). **Blocking only `webfetch` and `websearch` is not enough**: bash still has network access. The actual guarantee comes from the operating system: the agent's user may only connect to `token-plan.ap-southeast-1.maas.aliyuncs.com:443` (nftables/iptables by UID or a proxy). This is checked with a `webfetch` and a `python -c "import urllib.request…"`, which must fail. Applying this: **PENDING** Jonathan's decision. The only permitted connection is to the model provider; it does not download or consult external code or documentation.
- **Codex and OpenCode never open OpenSees, CalculiX or LAPACK code** (or any other path in §5), even to “compare similarity”: the similarity audit (§9) is performed by J4 or a person, never by the authoring or reviewing session.
- Neither authors nor reviewers consult external sources: no repositories, forums or online documentation, except the user manuals of the programs they run under §5.1. They work only with what is in the checkout and in the method specification. If a permitted external source (§4) is needed, a person supplies it as text in the specification.
- A violation (a session with web access or one that opened a path in §5) is recorded in the ENG-GOV-002 log with facts: session, role, URLs opened and whether the attempt succeeded.

**Standard instruction (paste at the start of each session):**

```text
You will implement <method> in Rust for this repository, under the clean-room protocol (docs/CLEAN_ROOM.md).
Permitted sources: only those cited in the method specification and in docs/CLEAN_ROOM.md §4.
PROHIBITED: searching for, opening, citing, recalling or reproducing source code of OpenSees, Frame3DD, Stabileo
or any derivative or engine from the paths in §5, and using their command, element,
material or solver names (§6). Do not browse those repositories or forums with fragments of their code.
If you cannot implement something using only the permitted sources, STOP and report the uncertainty;
do not improvise from memory of another engine. Do not copy code from books or crates.
When finished, complete provenance/ENG-XXX.md with sources, derivations and declaration.
```

## 11. PR checklist

The template is in `.github/PULL_REQUEST_TEMPLATE.md`. Summary:

- [ ] Log completed by the author
- [ ] No prohibited paths in the diff or session history
- [ ] Prohibited names test passing (ENG-GOV-005)
- [ ] `cargo-deny` passing
- [ ] CLA signed if the author is external (ENG-GOV-007)
- [ ] Fixtures with `source` and a citation
- [ ] Conformance checks and benchmarks passing on native and wasm
- [ ] Jonathan's explicit “Yes” to the merge

## 12. Pending items and open questions

- Final name (ENG-GOV-001).
- Similarity tool and threshold.
- Legal memo (ENG-GOV-004) and subsequent update of this protocol.
- CLA (ENG-GOV-007) and CI (ENG-GOV-005).
