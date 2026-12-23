# Bitácora de sala limpia · ENG-ANL-012

- Ticket / PR: MAM-1055, espectro con fuerzas, derivas, masa residual y direcciones. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-23 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: amplía `spectrum` de `ENG-ANL-004`. `engine-input/1` gana `secondary_factor`, `residual_acceleration` y las reglas `percentage` y `cqc3`; `results/1` gana `base_force`, `members`, `shells` y `stories` en cada envolvente y `concurrent` en cada estación. Todos opcionales.
- Fuentes permitidas usadas: el código y las bitácoras de este repositorio. No se abrió ningún libro, artículo ni página externa. El nombre CQC3 es el de uso común; la expresión se deduce aquí.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-api/tests/spectrum.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Recuperar antes de combinar

El problema es lineal. El modo `n` da la fuerza `Γ_n Sa_n M φ_n`, así que cada respuesta `R` vale `Γ_n Sa_n r_n`, donde `r_n` es la de la carga estática `M φ_n`. Se resuelve y se recupera una vez por modo, con todas las comprobaciones de equilibrio, y sirve para todas las direcciones y espectros.

Cada valor se combina por separado: `R² = Σ_n Σ_m ρ_nm R_n R_m`. La deriva y la fuerza de un piso son valores como los demás. Restar desplazamientos ya combinados o sumar fuerzas ya combinadas da otro número, porque se han perdido los signos.

`K g = M φ_n` se resuelve otra vez en lugar de usar `φ_n/ω_n²`: así el equilibrio no depende de cuánto convergió el modo.

El módulo `patterns` guarda esta recuperación y la comparten `timeHistory` y el espectro.

## 2. Masa fuera de los modos

La fuerza `M (r − Σ_n Γ_n φ_n)` es la inercia, por unidad de aceleración, de la masa que los modos no representan. Sus modos son más rígidos que los pedidos y se mueven casi con el suelo, así que su respuesta es estática. Se multiplica por `residual_acceleration`, que pone el usuario, y se suma con SRSS: `R_d² = R_modos² + R_res²`. Con todos los modos la fuerza es nula.

No se separa la parte rígida de los modos que sí se piden, que sumaría algebraicamente con la residual.

## 3. Direcciones

Con `a_d` el factor de cada dirección:

- `srss` y `weightedSum`: como en `ENG-ANL-004`.
- `percentage`: `max_p (a_p R_p + s Σ_{d≠p} a_d R_d)`. Con `s ≤ 1` el máximo está en el mayor `a_p R_p`.
- `cqc3`: los dos primeros espectros giran juntos un ángulo θ respecto a los ejes 1 y 2, perpendiculares.

Sea `A^s_ij` la covarianza modal de la respuesta al movimiento según `i` y según `j`, los dos con el espectro `s`. El primer espectro actúa según `(c, s)` y el segundo según `(−s, c)`:

`R²(θ) = c² A¹₁₁ + 2cs A¹₁₂ + s² A¹₂₂ + s² A²₁₁ − 2cs A²₁₂ + c² A²₂₂ + A³₃₃`

Con el ángulo doble es `m + p cos 2θ + q sin 2θ`, donde

- `m = (A¹₁₁ + A¹₂₂ + A²₁₁ + A²₂₂)/2 + A³₃₃`,
- `p = (A¹₁₁ − A¹₂₂ − A²₁₁ + A²₂₂)/2`,
- `q = A¹₁₂ − A²₁₂`.

El máximo es `m + √(p² + q²)`, sin buscar ángulos. Cada respuesta tiene el suyo. Los dos espectros pueden ser cualesquiera, no solo proporcionales.

Con `cqc3`, `base_shear` de la combinación es la SRSS de los cortantes de cada dirección, porque cada uno se mide según su eje. `base_force` sí lleva el ángulo crítico.

## 4. Axil y momentos a la vez

Sea `C_ij` la covarianza de dos respuestas de una sección. Entre los estados con la misma probabilidad, el que da el máximo de `i`, `√C_ii`, tiene en `j` el valor `C_ij/√C_ii`. `concurrent` da esa fila para N, My y Mz. El signo de la fila entera puede cambiar, y el de un solo valor no.

- Entre direcciones con `srss`, `C` es la suma de las de cada dirección con `a_d²`.
- Con `cqc3`, es la del ángulo crítico de `i`.
- Con `percentage` y `weightedSum` no hay una covarianza: la fila es la suma de las filas de cada dirección con los mismos pesos que dan el máximo de `i`.

Las tres filas son tres puntos de la superficie de estados posibles, no la superficie entera.

## 5. Diafragmas

La forma modal se expande a los nudos esclavos siempre. Antes solo se hacía si había grados de libertad sin masa que condensar. Con masa en todos, los esclavos quedaban en cero y faltaban en la participación: un piso con 50 t en sus cuatro nudos representaba unas 11 t en X y 13 t en Y; en `spectrum-building` el cortante salía 4,7 veces menor.

## 6. Asentamientos

El espectro es el cambio que causa el sismo. La entrada anula los desplazamientos impuestos de los apoyos, que el modelo puede tener para sus casos estáticos.

## 7. Torsión accidental

La masa puede no estar donde el modelo la tiene. En cada dirección, el cortante de cada piso es una respuesta más: se suma en cada modo y se combina con la misma regla, `V_i`. Lo que cada planta añade es `F_i = V_i − V_{i+1}`, y su momento, `T_i = F_i e b_i`, con `b_i` el ancho del piso transversal a la dirección. Se reparte como una aceleración de giro alrededor del centro de masa, sin resultante (`ENG-LOAD-006`, §4), y los momentos de todos los pisos actúan a la vez como carga estática.

El signo del giro es libre, así que su respuesta `t` se suma a cada valor en valor absoluto: `E + |t|`. Se hace en cada dirección antes de combinarlas. En `cqc3`, donde no hay un máximo por dirección que sumar, el total suma la SRSS de los `|t|`, que no es menor que combinarlos antes.

En `concurrent`, la fila del máximo de `i` suma a cada `j` su torsión con el signo que hace máximo a `i`.

La amplificación es la de `ENG-LOAD-006`, con los desplazamientos estáticos de `F_i ± T_i` y el mayor factor de los dos lados.

Con el mismo ancho en todos los pisos, el momento que cruza cada uno es `e b V_i`, y en la base `e b V`. Combinar por separado la fuerza máxima de cada planta daría más: esas fuerzas no son simultáneas, y en una torre de 20 pisos suman un 59 % más que el cortante basal. `F_i` puede ser negativa si el cortante combinado baja hacia la base. No se desplaza la masa en los modos, que es el otro método habitual y capta el acoplamiento dinámico.

## 8. Límites

- Las envolventes no tienen signo ni están en equilibrio. Todavía no hay combinaciones con la gravedad: el espectro rechaza `combinations`.
- `concurrent` solo existe en barras. En un muro de láminas, el axil y los momentos de su grupo en cada piso son máximos por separado.
- En una barra sobre suelo elástico el máximo puede caer entre dos estaciones.

## 9. Comprobaciones

- Dos pisos de cortante con sus modos escritos a mano: derivas, cortantes y momentos con CQC, y diferencia con restar envolventes.
- Un modo con masa residual, igual a los dos modos con esa aceleración en el segundo.
- Mástil con la misma rigidez en X e Y y espectros girados 37°: las tres reglas y sus momentos a la vez, a mano.
- Edificio 3D asimétrico con muro, tres espectros distintos y ejes girados, contra un cálculo aparte en NumPy con la flexibilidad de casos unitarios. Con 54 y 6 modos y con y sin masa residual, todos los valores coinciden con 6e-10 relativo. `cqc3` coincide con un barrido de 2001 ángulos con 3e-7, lo que permite el paso del barrido.
- Diafragma con masa en todos los grados de libertad: los modos representan toda la masa.
- Edificio de 20 pisos con losas, núcleo y columnas, 3405 nudos: el cortante del primer piso es la fuerza sobre el suelo con 3e-12.
- Torsión accidental con un modo: las fuerzas de planta salen de los cortantes, y cada estación aumenta lo que dan esos momentos en un caso estático aparte, con `srss`, `percentage` y `cqc3`, en dos direcciones giradas.
- Amplificación en una planta con un lado tres veces más rígido: el factor del lado peor, con el sistema de dos ecuaciones de `ENG-LOAD-006`.
