# Clean-room log · ENG-ASM-002

## Integration with main (2026-10-13)

- Ticket / PR: ENG-ASM-002, branch `j2/eng-asm-002`, PR #60; resolution of the
  ongoing local merge with `origin/main`, including the `solve_cases` extension from #52.
- Author: Codex (GPT-6-based agent), implementer role. Independent review
  of this integration: PENDING; not attributed to previous reviews.
- Sources: the local versions of both branches in the merge index
  stages; own contracts and code of `engine-assembly`, `engine-analysis`,
  `engine-model`, `engine-core` and `engine-linalg`; own tests and logs
  `ENG-ASM-001.md` and `ENG-ANL-001.md`; `docs/CLEAN_ROOM.md`. No network, external
  queries, oracles, third-party code or new dependencies.
- Declaration for this session: I did not consult source code from OpenSees, Stabileo
  or the engines or paths prohibited by `docs/CLEAN_ROOM.md`.

### Integration decisions

`DofMap` retains a single geometry representation:
`BTreeMap<NodeId, (Dim, [Real; 3])>`. `geometry()` obtains dimension and position
to validate diaphragms; `coordinates()` obtains the position from that same
entry for force moment arms and `engine-analysis` recovery.
The original coordinates and ENG-E-0003 with missing node entity are retained.
No copy of the positions is added.

`solve_cases` validates the full batch before factorizing, retains order
and factorizes `K_red = T_fᵀ K T_f` only once. Each case uses exactly the
`reduced_rhs` of `solve`: `T_fᵀ(factor F − K u_0)`. Both return free
independents; `Constraints::expand` recovers `u = T_f q_f + u_0`, including
slaves and prescribed masters. The factor scales only F, never u_0.
Without diaphragms main's partition is retained:
`K_ff u_f = factor F_f − K_fp u_p`.

`R_p = (Tᵀ(Ku − factor F))_p` is retained: the reaction of a prescribed master
includes the forces of its slaves. Without master-slave constraints it
reduces to `K_pf u_f + K_pp u_p − factor F_p`. A dependent DOF is not reported
as a support reaction.

All solving methods use the same translation of ENG-E-0006 to
node, DOF and global numbering. An inconsistent backend diagnostic gives
ENG-E-0012, including «El solver informó un GDL global inexistente.» if global
labeling fails. An invalid public query to `DofMap::label` retains
ENG-E-0010; it is not confused with an internal solver violation.

`StaticLinear` still uses `solve_cases` and expands the results. Its
free residual is now `T_fᵀ(Ku − factor F)`; the relative scale uses
`max(1, ‖T_fᵀ Ku‖∞, ‖T_fᵀ factor F‖∞)`. Selecting only the physical rows of
masters would omit the actions transferred by slaves. Global
equilibrium retains all physical forces, their moment arms and the projected
support reactions. The methods do not modify accepted or trial states.

### Original derivation and analytical tests

Shared Fixture `crates/engine-assembly/tests/fixtures/rigid_cases.rs`:
two slaves at (1,1,3) and (3,1,3) m, master at (0,0,3) m, and two springs
Ux/Uy with k=100 N/m per slave. Each restrained anchor coincides with its slave;
all springs are on the same floor, so no out-of-plane
couple is introduced without a support to balance it. Each pair contributes the energy
`½k[(Ux − yθ)² + (Uy + xθ)²]`, with θ=Rz and moment arms relative to the master.
By summation and differentiation with respect to (Ux,Uy,θ):

```text
K_ind = [ 200     0   -200
            0   200    400
         -200   400   1200 ]
```

Load A=(10,20,5) at the first slave is transferred to (10,20,15) at the
master; B=(-20,10,-5) at the second is transferred to (-20,10,45). Forces
are in N and moments in N·m. With prescribed Ux=a=0.03 m:

```text
θ  = [factor (Mz − 2 Fy) + 200 a] / 400
Uy = factor Fy / 200 − 2 θ
R_maestro,Ux = 200 a − 200 θ − factor Fx
```

With free master: `θ = factor (Mz + Fx − 2 Fy) / 200`,
`Ux = factor Fx / 200 + θ` and the same expression for Uy. The slaves satisfy
`Ux_s = Ux − y θ`, `Uy_s = Uy + x θ`, `Rz_s = θ`; anchors have
zero displacement and reactions `−100 Ux_s`, `−100 Uy_s`.

Batches A×2, B×(−1) and an empty case ×0 are compared with these expressions,
with `solve` case by case (exact equality of the reduced vectors), and with
each slave's constraints. The counter confirms one factorization
per batch and one solve per case. Free and prescribed master,
result order and preservation of distinct accepted and trial states are tested.
Analytical tolerance: `1e-12 max(1, |esperado|)`.

In `engine-analysis/tests/diaphragm.rs`, global recovery, reactions, forces
and moments about (4,-2,1) m and zero projected residual are also
checked. A test solver returns half the solution:
the physical rows of masters have zero stiffness, but the projected
residual detects the error (norms 20 and 22.5, relative values 0.5).

It is verified that a late invalid case (duplicate, missing, NaN, infinity
or overflow when projecting finite forces with moment arm x=3) prevents any
factorization/solve of the batch and preserves both states. Previous
tests from main and the branch are retained, including solver errors.
The formulas are original derivations; no outputs from other engines were used
and they are not attributed to a book not consulted.

### Local integration verification

Commands run with `/home/box/.cargo/bin` in PATH and
`CARGO_NET_OFFLINE=true`, without network access:

- `cargo fmt` and final check `cargo fmt --check`: successful.
- `cargo clippy --all-targets -- -D warnings`: successful.
- `cargo test --workspace`: successful; includes four new integration
  tests (two assembly and two analysis tests), plus existing tests
  from both branches and doctests.
- `RUSTDOCFLAGS='-D warnings' cargo doc --no-deps --workspace`: successful.
- `cargo check --workspace --target wasm32-unknown-unknown`: successful.
  Compilation was verified; execution in a wasm runtime is not claimed.
- `git diff --check`: successful; working files without merge markers.
- Libraries `engine-assembly` and `engine-analysis` without `panic!`, `unwrap` or
  `expect`; no new dependencies.

No `git add`, commit or push. The index retains the merge stages in
`dofmap.rs` and `system.rs` (status `UU` until the user adds the files);
the working contents are resolved. The merge remains open.

## Enlaces rígidos entre nudos (MAM-1055, fase E)

- Autor: Amp, subagente · 2026-12-27. Revisor de sala limpia: PENDING.
- Fuentes: ninguna externa. Cinemática del sólido rígido y trabajo virtual, deducidos aquí.
- Declaración: no consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados.

`model.rigid_links` amplía la transformación `u = T_f q_f + u_0` de los diafragmas. Con `r` del maestro al esclavo, cada componente elegida del esclavo tiene su fila: `u_s = u_m + θ_m × r`, `θ_s = θ_m`. Las demás quedan libres. No hay penalización: el esclavo sale del sistema.

**Cadenas.** Cada componente sigue como mucho a un nudo. Las filas se ordenan de forma que cada una vaya después de las que necesita, y se sustituyen hasta dejar solo componentes independientes. Si el orden no existe hay un ciclo y se rechaza. Un piso rígido entra en el mismo orden.

**Fuerzas.** Con el residuo `Ku − F`, en orden inverso, la fuerza de un esclavo es su residuo más lo que le traen los suyos, y pasa al maestro por la traspuesta de su fila. Así cada nudo queda en equilibrio y los pisos reciben lo que cuelga de ellos. Los modelos sin enlaces siguen el camino anterior, con los mismos bytes.

**Segundo orden.** El brazo que gira mueve además `½ θ × (θ × r)`, y la fuerza `λ` del enlace trabaja en ese desplazamiento: `½ θᵀ[½(λrᵀ + rλᵀ) − (λ·r)I]θ`. Esa matriz se suma a `Kg` en los giros del maestro, con `λ` del estado de referencia. En un puntal vertical de altura `h` con compresión `P` da `−P h`, el momento que falta. Para momentos transmitidos no se añade nada: su efecto depende de cómo se aplican. En los métodos de Newton no se incluye.

**Pisos semirrígidos.** No se añade un bloque: una lámina de membrana ya lo es. `a_membrane_is_a_semi_rigid_floor` compara dos líneas de pórticos unidas por un tablero que solo trabaja a cortante con la solución a mano, de casi suelto a casi rígido, a 1e-9. Los giros `Rz` de sus nudos deben quedar libres: sujetos, el giro de la membrana añade un 25 % a la rigidez a cortante del tablero.

Comprobado en `crates/engine-api/tests/rigid_links.rs`:

| Caso | Referencia | Tolerancia |
|---|---|---|
| Pórtico en el espacio con brazos verticales y laterales, estático | El mismo con `offset_i` y `offset_j`, que llevan el brazo dentro del elemento | 1e-8 |
| Pórtico plano con brazos inclinados: P-Delta y pandeo | Lo mismo | 1e-8 |
| Periodos y fuerzas de piso, con un enlace que cruza el nivel | Lo mismo | 1e-9 y 1e-8 |
| Piso rígido, poste y brazo encadenados | La carga llevada al nudo con su momento | 1e-8 |
| Articulación entre dos ménsulas | Reparto por `3EI/L³` | 1e-9 |

En el espacio, `Kg` de los enlaces y de `offset_i` no coinciden si la fuerza no va según el brazo: el elemento solo cuenta la parte según el brazo, como una barra rígida, y el enlace también la que lo cruza, que acopla dos giros. En el pórtico del espacio de la prueba las reacciones de P-Delta difieren en 8e-4. En el plano las dos matrices son la misma.

**Por etapas.** Un enlace actúa desde que alguna pieza llega a su esclavo. Entonces activa las componentes del maestro que necesita, y así por la cadena y los pisos hasta que nada cambia. Un esclavo al que ninguna pieza llega nunca existe mientras existe su maestro. Los desplazamientos se suman por incrementos, así que un esclavo nuevo parte de su posición de proyecto, o de `u_m + θ_m × r` con `deformed`, y luego sigue al maestro. La fluencia y la retracción están en las piezas y no cambian las filas del enlace. Un maestro que se asienta mueve a los suyos.

En segundo orden el brazo real de un esclavo nuevo es `r + a`, con `a = u_s − u_m − θ₀ × r` del momento en que nace, y su giro cuenta desde entonces. El maestro recibe además `a × λ`, y la matriz de arriba actúa sobre `θ − θ₀`. `a` no cambia después. Como en P-Delta, `λ` sale de las fuerzas de primer orden de las piezas.

Comprobado en `crates/engine-api/tests/staged_ties.rs`:

| Caso | Referencia | Tolerancia |
|---|---|---|
| Pórtico, en el espacio y en el plano, cuya viga y enlaces llegan en la segunda etapa; viento, asiento, 5000 días de fluencia y retracción, retirada de la viga, combinación y `change` | El mismo con `offset_i` y `offset_j` | 1e-7 |
| El mismo en el plano con segundo orden y `deformed` | Lo mismo | 1e-7 |
| Ménsula ya doblada que recibe un brazo en su sitio de proyecto, segundo orden | Momento en la base, `Σ P (x + u)`; sin `a` faltaría más de 1e-3 | 1e-4 |
| Piso, brazo encadenado con carga y enlaces en una etapa | `linearStatic` | 1e-9 |
| Maestro que se asienta y gira | A mano | 1e-9 |

El tercer caso no llega a 1e-8 porque `λ` es de primer orden: falta un término `λ r θ²`. La diferencia es 4e-5 con las cargas de la prueba y 4e-4 con diez veces más.
