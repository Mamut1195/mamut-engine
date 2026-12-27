# Bitácora de sala limpia · ENG-ANL-010

- Ticket / PR: MAM-1055, método `pushover`. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-23 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: `engine-input/1` gana el método `pushover` y `results/1` el bloque opcional `pushover`. Los demás documentos no cambian.
- Fuentes permitidas usadas: el código y las bitácoras de este repositorio, en especial `ENG-SFC-010` y `ENG-ANL-008`. No se abrió ningún libro, artículo ni página externa.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-analysis/tests/pushover.rs` y `crates/engine-api/tests/pushover.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Control de desplazamiento

Primero se aplica la gravedad `G`. Después se busca el equilibrio `f(u) = G + λ F` con el desplazamiento de control impuesto, `u_c = d`; las incógnitas son los demás desplazamientos y `λ`. Cada iteración usa una sola factorización:

`K δr = R`, `K δf = F`, `δλ = (d − u_c − δr_c)/δf_c`, `δu = δr + δλ δf`.

La curva puede bajar después de la resistencia máxima, donde el control de carga no encuentra solución.

El equilibrio se acepta cuando el mayor residuo es menor que `tolerance` por la mayor fuerza interna o de gravedad, incluidas las de los apoyos.

## 2. Correcciones que no llegan al equilibrio

Una fibra que abre y cierra su grieta cambia de rigidez de golpe, y las correcciones completas pueden repetir los mismos estados sin fin.

Desde la segunda iteración se mide el trabajo de las fuerzas sin equilibrar sobre la corrección, `δu · R`. Si cambia de signo, la corrección pasó el mínimo de la energía y se acorta hasta cerca de su cero; si no baja, se alarga. Hay seis cambios de longitud como máximo. Con un patrón de fuerzas en varios nudos, `λ` cambia en la corrección y la energía es aproximada. La primera corrección siempre es completa porque impone `u_c`.

Cada paso empieza donde lleva el anterior, en proporción a su avance. En el pórtico del apartado 4 eso baja las iteraciones de 130 a 75. Si no converge, empieza en el último equilibrio, y después prueba con correcciones completas.

Un paso que falla se divide a la mitad, hasta cinco veces, siempre desde el último equilibrio. Si tampoco así, cuando una columna se aplasta de golpe y no hay equilibrio cercano, se toma el más próximo dentro del paso; la curva muestra la caída. Si no hay ninguno, la curva termina, conserva lo calculado y `stopped` da la causa.

`nonlinearStatic` acorta con el mismo criterio las correcciones que se pasan, solo si hay barras de fibras. Con resortes no cambia.

## 3. Comprobaciones

- **Columna elástica con axil**: `EI v″ = H (L − x) + P (Δ − v)` da `Δ = H (tan kL − kL)/(P k)`, con `k² = P/EI`. Error menor que 1e-5 con una barra.
- **Rótula plástica**: con la base del todo plastificada, `H L + P Δ = fy b h²/4 − P²/(4 b fy)`. Error menor que el 1 % con una barra.
- **Ciclos**: el acero cinemático descarga con la rigidez inicial y el ciclo se cierra.
- **Hormigón sin armar**: con axil P resiste entre 0,8 y 1,05 veces `P h/2`. Con `Δ > h/2` la fuerza lateral cambia de signo y sujeta la columna.
- **Unidades**: la misma columna en tres sistemas.
- **Equilibrio global** de un pórtico: menor que 1e-3 N entre reacciones y cargas.

## 4. La malla no cambia la resistencia

Pórtico de hormigón armado de 6 m por 3 m, con columnas de 0,40 m y viga de 0,30 × 0,50 m, gravedad y segundo orden, llevado a 0,12 m en pasos de 4 mm. Todas las curvas llegan al objetivo:

| Partes por barra | Fuerza máxima, kN | Iteraciones | Tiempo, s |
| --- | --- | --- | --- |
| 1 | 304,8 | 75 | 0,03 |
| 2 | 300,9 | 90 | 0,06 |
| 4 | 302,0 | 97 | 0,09 |
| 8 | 303,0 | 107 | 0,19 |
| 16 | 303,7 | 112 | 0,43 |
| 32 | 304,0 | 116 | 0,69 |

La diferencia es del 1,3 %. La barra anterior, de deformación supuesta, daba de 481 a 267 kN y se cortaba con mallas finas. Con pasos de 0,5, 2, 4 y 10 mm y una parte, 304,8 kN.

`crushing_length` cambia poco la resistencia máxima, de 299 a 306 kN entre 0,2 y 0,8 m con una parte, y más la caída posterior.

Pórtico de 4 pisos y 3 vanos hasta 0,40 m, con una parte por barra: máximo de 50,1 veces el patrón y 23,8 a 24,1 al final con pasos de 2, 4 y 20 mm, entre 4 y 7 s. Con dos partes, 51,8 de máximo; con 20 mm llega al objetivo y con 4 mm se detiene en 0,162 m, con el hormigón de la base a una deformación de 0,056, siete veces `ecu`. Después de aplastarse la base hay varios equilibrios posibles, y la rama puede depender de la malla y del paso.

Pórtico de 10 pisos y 5 vanos: la curva termina en 0,155 m, al empezar a aplastarse una columna de la base con 3,8 MN. Aplastada solo resistiría `0,16 · 5,6 + 2 · 1,2e-3 · 420 = 1,9 MN`, así que no puede sostener la gravedad. Es el colapso.

## 5. Hormigón que se ablanda

Donde el hormigón se fisura la tangente es negativa y la corrección no baja la energía. Los elementos que se ablandan dan además su rigidez sin ablandamiento (ENG-MAT-005), con la que cada corrección la baja, pero que cerca del equilibrio solo reduce el error en una proporción fija. Por eso:

1. Se empieza con la tangente. Si una corrección deja más de la mitad del desequilibrio, sigue la rigidez sin ablandamiento. En `pushover` y en la historia el paso vuelve antes al último equilibrio (sección 5.1).
2. La tangente vuelve cuando el desequilibrio baja a la décima parte del que dejó al fallar, y cada vez que falla, a la décima parte de donde volvió la última. Sin esa segunda condición las dos rigideces podían repetir los mismos estados sin acabar. En un paso que ya empieza con la rigidez sin ablandamiento, cuando baja de 1e-3 de la mayor fuerza. No se mezclan iteraciones anteriores, salvo que haya rótulas: con fisuras distintas empeoran la corrección.
3. Una fila de fisuras se abre una tras otra sin equilibrio intermedio, y dividir el paso no ayuda. El intento desde el último equilibrio puede usar ocho veces `max_iterations`, y también cada paso de `timeHistory`.

Está en `engine-analysis/src/softening.rs` y lo usan `pushover`, `nonlinearStatic` y la historia no lineal. Los vectores de Ritz siguen con la tangente. Sin elementos que se ablanden nada cambia: 78 de los 79 ejemplos de entrada dan los mismos números, y el otro es `pushover-wall`.

Muro de 3 × 6 m y 1500 kN, empujado en su plano. «Antes» es la versión sin este apartado; las iteraciones son las de toda la curva:

| Elementos | Recorrido y paso, mm | Antes | Ahora |
| --- | --- | --- | --- |
| 3 × 6 | 30; 1 | se detiene en 3,3 | llega, 917,9 kN |
| 3 × 6 | 30; 0,25 | se detiene en 3,8 | llega, 917,8 kN |
| 6 × 12 | 30; 1 | se detiene en 6,5 | llega, 858,1 kN |
| 6 × 12 | 30; 0,25 | se detiene en 4,4 | llega, 858,5 kN |
| 6 × 12 | 12, −12 y 20; 0,4 | se detiene en 5,6 | llega, 733,7 kN |

Edificio de 5 pisos, 255 barras con rótulas y cuatro muros, hasta 0,10 m en pasos de 5 mm:

| Láminas por muro y piso | Antes | Ahora |
| --- | --- | --- |
| 2 × 2 | 2034 iteraciones, 52,6 s | 257 iteraciones, 4,3 s; la fuerza final cambia 1,4e-5 |
| 4 × 4 | se detiene en 5 mm tras 88 s | llega en 30 s, y en 50 s con segundo orden |

`pushover-wall`, con pasos de 1 a 0,02 mm: la versión anterior solo terminaba con el de 1 mm. Ahora terminan todos, la fuerza a 4 mm varía menos de 1e-5, y la reacción leída del último estado es la de la curva.

Muro de 2 × 6 m con 600 kN, tracción de 1,5 MPa y 8 × 24 láminas, empujado hasta 50 mm. Antes se detenía en 2,4 mm. Ahora llega, con una fuerza máxima de 281,660 kN tanto con pasos de 1 mm como de 0,5; sin tracción son 281,33 kN, porque al final la dan las barras. Con 4 × 24 láminas, 290,59 y 290,22 kN. Con los modos corregidos pero sin la segunda condición del punto 2, el de 0,5 mm se detenía en 38,4 mm.

El muro empujado fuera de su plano hasta 0,35 m, con 600 kN y segundo orden, llega con 3 × 6, 4 × 12 y 6 × 24 elementos en los dos sentidos. El de 4 × 12 se detenía en 0,04 m. Donde antes ya llegaba, da los mismos números con casi las mismas iteraciones, de 57 a 58 en el de 6 × 24.

Los modos internos de cada lámina se equilibran con el mismo criterio: 20 iteraciones con la tangente y las siguientes con la rigidez sin ablandamiento. En estas la corrección se alarga mientras la fuerza sin equilibrar siga empujando más de la mitad que al empezar: junto a un equilibrio inestable de los modos, el movimiento crecía solo un 4 % por iteración y 200 no bastaban. Con `nonlinearStatic`, el muro de 6 × 12 llega a 700 kN, el 82 % de su resistencia, con `max_iterations` de 400; un escalón usa 108.

### 5.1. Un mismo desplazamiento y varios dibujos de fisuras

Mientras se abre una fila de fisuras hay varios equilibrios con el mismo desplazamiento. En el muro de 3 × 6, a 6,4 mm, son 430,9 y 449,2 kN. Antes la tangente llevaba a uno u otro según dónde estuviera al fallar. Acortar el paso no ayudaba: con pasos de 0,8 a 0,025 mm salía a veces uno y a veces el otro, siempre con las mismas cinco cifras.

Ahora, cuando la tangente falla por primera vez, el paso vuelve al último equilibrio y baja desde ahí con la rigidez sin ablandamiento. Ese camino depende solo del estado de partida, que sí converge al acortar el paso. Fuerza en kN:

| Muro, mm | Paso 0,8 | 0,4 | 0,2 | 0,1 | 0,05 | 0,025 |
| --- | --- | --- | --- | --- | --- | --- |
| 3 × 6, a 6,4, antes | 447,27 | 449,20 | 430,90 | 430,89 | 449,20 | 449,20 |
| 3 × 6, a 6,4, ahora | 449,20 | 449,20 | 449,20 | 449,20 | 449,20 | 449,20 |
| 3 × 6, a 8, antes | 486,45 | 511,67 | 486,46 | 486,46 | 511,67 | 511,67 |
| 3 × 6, a 8, ahora | 511,67 | 511,67 | 511,67 | 511,67 | 511,67 | 511,67 |
| 3 × 6, a 12, antes | 571,76 | 571,72 | 571,75 | 571,75 | 571,74 | 585,88 |
| 3 × 6, a 12, ahora | 571,76 | 588,59 | 588,59 | 585,88 | 585,88 | 585,88 |

Con 6 × 12 elementos y pasos de 0,8 a 0,1 mm la fuerza cambia un 1 % como mucho; antes, un 2 %. En ciclos de 12, −12 y 20 mm con 3 × 6 elementos, las curvas con pasos de 0,1 y 0,05 mm coinciden en 1e-3 en los puntos leídos. Con 0,4 mm hay puntos, mientras se abre la fila, que difieren un 5 %, y con 0,2 mm queda uno; la fuerza máxima cambia menos de 1e-3. Un paso largo aún puede saltarse una fisura: conviene repetir con la mitad del paso. Que haya varios equilibrios es propio del modelo, y no se sabe cuál seguiría un muro real.

`nonlinearStatic` no vuelve atrás: con carga impuesta los dos caminos daban ya el mismo desplazamiento, con 10, 20, 80 y 160 escalones, y volver gasta iteraciones de `max_iterations`.

## 6. Límites

No acepta diafragmas, temperatura, láminas ni combinaciones. `second_order` exige que todas las barras sean `frame2d.fiber`, porque una elástica dejaría fuera su propio efecto P-Delta. El patrón lateral es fijo.

## 7. Control según un ángulo, excentricidad y suelo (fase E)

- Autor: Amp, subagente · 2026-12-27. Fuentes: ninguna externa. Revisor de sala limpia: PENDING.

**Control.** El desplazamiento controlado puede ser una suma con pesos, `u_c = cᵀu`: según un ángulo, `c = (cos θ, sin θ)` en X e Y de un nudo. Si el nudo sigue a un piso rígido, `c` se lleva a los desplazamientos libres con la transformación de los enlaces. La iteración es la de la sección 1 con `cᵀδr` y `cᵀδf`. Donde la tangente es singular, el resorte que tira del control es `s c cᵀ`, sin fuerza en la solución. El cortante de la curva es `λ cᵀF`. Con un solo grado de libertad las operaciones son las mismas que antes.

**Excentricidad.** La fuerza de cada piso es lo que su cortante suma al de encima. Se añade el momento `fuerza × eccentricity × ancho`, con el ancho del piso a través de la dirección, repartido por las masas como la torsión accidental de ENG-ANL-012.

**Rótulas en el vano.** No se programan: una rótula dentro de una barra es la de un extremo de una de sus dos partes. `a_hinge_inside_a_beam_is_at_the_end_of_a_part` compara una viga biapoyada con `k = 3EIL/(a²b²)`, `P = M L/(a b)` y el giro `δp (1/a + 1/b)`, a 1e-6.

**Suelo.** `elastic_plastic`: `σ = E(ε − ε_p)` hasta el límite de cada lado, y después `ε_p = ε − σ_y/E`. Con límite cero ese lado se suelta y `ε_p` no cambia, así que vuelve a tocar donde se soltó y no crece una holgura en cada ciclo.

**Deformación en la ley escrita.** La rama que baja del hormigón se alarga `r = max(1, crushing_length/(w L))`, con `w` el peso de la sección. `law_strains` deshace lo que pasa del máximo, `ε_c0 + (ε − ε_c0)/r`: las dos deformaciones tienen la misma tensión, cada una en su ley.

Comprobado en `crates/engine-laws/tests/elastic_plastic.rs`, y en `pushover.rs`, `pushover_space.rs` y `hinges.rs` de `crates/engine-api/tests`:

| Caso | Referencia | Tolerancia |
|---|---|---|
| Edificio elástico empujado según tres ángulos, en nudos maestro y esclavo | `linearStatic` | 1e-9 |
| Dos resortes, uno agotado, empujados a 45° | A mano | 1e-6 |
| Reparto uniforme con excentricidad 0,05 y −0,3, en X e Y | `linearStatic` con el momento de cada piso | 1e-9 m |
| Ciclos de un resorte con límites distintos, cero y sin límite | A mano | 1e-6 |
| Deformación escrita de cada sección de una columna aplastada | La fórmula con los pesos de Gauss-Lobatto | 1e-12 |
