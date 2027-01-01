# Bitácora de sala limpia · ENG-ELM-018

- Ticket / PR: MAM-1055, muros y losas no lineales. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: `ReinforcedShell` en `engine-elements-shell`; `SecondOrderSlab` en el mismo crate; `second_order` de `nonlinearStatic`; `reinforced` de `model.shell_sections` en `engine-input/1` y `strains` de cada lámina en `results/1`.
- Fuentes permitidas usadas: el código y las bitácoras de este repositorio. No se abrió ningún libro, artículo ni página externa. La fórmula del panel sale del equilibrio, abajo.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-elements-shell/tests/reinforced.rs` y `second_order.rs`, y en `crates/engine-api/tests/reinforced_shells.rs` y `shells_second_order.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Elemento

Los desplazamientos son los de la lámina elástica de cuatro nudos (ENG-ELM-008), con sus dos modos incompatibles por componente. En cada punto de Gauss el espesor se divide en franjas con dos puntos cada una, a `±h/(2√3)`, de modo que la flexión en reposo es exacta. Cada punto lleva `CrackedConcrete` (ENG-MAT-005) y cada capa de barras una ley de un eje según `[c², s², sc]`.

Las amplitudes de los modos se hallan dentro del elemento: su fuerza debe ser cero. Newton con la tangente; si no es definida positiva, con la rigidez sin ablandamiento de ENG-MAT-005, y si no, con la de reposo; y la corrección se acorta donde el trabajo de la fuerza desequilibrada cambia de signo. Las amplitudes aceptadas son parte de la historia, para que la deformación de cada punto se pueda recuperar. La tangente se condensa; donde el hormigón se ablanda, los modos conservan una parte de su rigidez en reposo solo en la tangente, no en la fuerza.

El cortante transversal y la unión del giro normal son elásticos.

## 2. Panel a cortante

Con las dos armaduras en fluencia, `ax·fy` y `ay·fy` por ancho, y el hormigón con tensión solo según `θ`: `ax·fy = t·cot θ`, `ay·fy = t·tan θ`; `t = fy·√(ax·ay)`.

## 3. Segundo orden

La rigidez geométrica `Kg(N)` de la lámina (ENG-ELM-008 y 012) vale para un `N` fijo. Si `N` cambia con el desplazamiento, `Kg(N(u))·u` no es la derivada de ninguna energía y su tangente no es simétrica. Por eso el término entra en la deformación:

`ε = B u + ½ [Σ d,x²; Σ d,y²; 2 Σ d,x d,y]`, con `d` cada uno de los tres desplazamientos.

La energía es la de la sección con esa deformación. Fuerza y tangente son sus derivadas:

`f = ∫ (B + G)ᵀ σ`, `K = ∫ (B + G)ᵀ D (B + G) + Kg(N)`, con `G = ∂(½…)/∂u`.

- Con desplazamientos pequeños sobre un `N` dado, `K` es `K₀ + Kg(N)`: la misma `Kg` que usan `pDelta` y el pandeo, con los modos internos incluidos.
- `½ψ²` es lo que se acorta un muro que se inclina, y es lo que ya hacen las barras (ENG-ELM-016). Sin ese término, muros y columnas del mismo piso se acortarían distinto.
- Los modos internos se equilibran dentro del elemento también en la lámina elástica, porque su ecuación ya no es lineal. Las cuatro amplitudes son su historia, solo como punto de partida.
- En el triángulo los gradientes son constantes y las deformaciones que varían dentro no tienen media, así que basta sumar el término a la deformación media: `N = N̄(u) + D e`.
- El hormigón de `reinforced` responde a la deformación completa. Tangente y fuerza salen de la misma ley, fisurada o no.

Supone giros moderados: las curvaturas, el cortante transversal, las cargas y los ejes son los de la forma inicial. No es un cálculo de grandes giros, aunque un giro de sólido no da fuerza de membrana, sea cual sea el ángulo.

## 4. Comprobaciones

- Cuadrilátero alabeado y sin ángulos rectos: igual a la lámina elástica en reposo, a 1e-6; tangente contra diferencias finitas con fisuras, fluencia e historia previa, a 1e-4 de la mayor rigidez, con la parte simétrica de las diferencias; un movimiento de sólido no da fuerza.
- **Panel** con `ax/ay = 2,4`, en los dos sentidos: `fy·√(ax·ay)`, a menos del 1 %, del que 0,5 % es el endurecimiento del acero.
- **Franja de losa** con armadura distinta en cada cara, en los dos sentidos, hasta 25 veces la curvatura de fluencia: momento contra una integración propia de 4000 franjas, a 5e-3.
- **Muro** de 1,5 × 6 m, 900 kN y armadura asimétrica, contra una barra de fibras: resistencia 7,6 % mayor con 8 × 3 elementos, 5,2 % con 12 × 3 y 0,9 % con 24 × 6. Converge.

Con segundo orden:

- Tangente contra diferencias centradas, a 1e-8 de la mayor rigidez en láminas elásticas ortótropas con acoplamiento, de cuatro nudos alabeados y de tres, y a 1e-4 en `reinforced` con fisuras, fluencia e historia.
- Giro de 0,3 y −0,7 rad, en el plano y fuera de él, sin fuerza de membrana; con estiramiento, la exacta `D(λ² − 1)/2`.
- **Muro en voladizo** de 12 m con axil y fuerza lateral, en su plano y fuera de él, contra la viga-columna exacta con cortante, a 0,5 y 0,95 de la carga crítica: la rigidez lateral que queda difiere menos de 4e-3 de la inicial, con cuadriláteros y triángulos. A 0,1, 0,5 y 0,8 coincide con `pDelta` del motor a 1e-4, 1,2e-3 y 5,5e-3. La diferencia es la deformación axial de la gravedad, que `pDelta` no lleva a la rigidez.
- **Losa** apoyada en sus cuatro lados, comprimida o estirada a ±0,7 de `4π²D/a²`: la flecha cambia en `1/(1 − N/Nc)`, con error de 0,025 en la rigidez que queda.
- **Muro fisurado**, asimétrico, 600 kN, en los dos planos y sentidos, también después de la fuerza máxima: el momento de las reacciones es `H·L + P·Δ` a 1e-3.
- **Edificio** de tres pisos sin simetría, con los mismos muros en láminas o en barras: la amplificación de X, Y y el giro, entre 1,2 y 1,7, coincide a 1e-2.
- Coste, en release, en un edificio de 5 pisos y 255 barras con rótulas y 320 láminas elásticas: el empuje pasa de 6,5 a 7,6 s con las mismas 2 iteraciones por paso, y una historia de 300 instantes, de 16 a 33 s, porque las láminas dejan de estar en la matriz lineal. Sin `second_order` nada cambia: los 79 ejemplos de entrada dan los mismos números, bit a bit.
- **Historia**: masa sobre un muro con la mitad de su carga crítica y una fuerza súbita, `u(1 − cos ωt)` a 3e-3. Balance de energía a 1e-5, también con hormigón que se fisura.

## 5. Límites

- `reinforced`, solo con cuatro nudos.
- La flecha entre nudos no cuenta: un muro necesita varias láminas por piso. Fuera de su plano, con 6 en un voladizo la carga crítica sale un 1 % alta, y con 12, un 0,3 %.
- Cuando muchas fisuras se abren a la vez no hay equilibrio hasta que se abre la última, y ese paso pide muchas iteraciones (ENG-ANL-010, sección 5). `nonlinearStatic` no pasa de `max_iterations`: cerca de la resistencia conviene `pushover`.
- No ve el cortante de una losa. El punzonamiento se compara aparte en cada punto (ENG-ANL-016, sección 6), sin que la conexión pierda su resistencia.
- Con barras del todo plásticas (`b = 0`) en dos direcciones, el panel es un mecanismo de más de un grado de libertad y la curva se detiene con aviso.

## 6. Temperatura

**Error corregido el 2027-01-01.** En segundo orden la lámina no recibía la deformación libre: la fuerza nodal del calor estaba en la carga, pero la sección calculaba `N = D ε` con toda la deformación, y no `N = D(ε − ε₀)`. Un `N` que no existe entraba en la rigidez geométrica. Ocurría en `nonlinearStatic`, `pushover` y `timeHistory` con `nonlinear`, todos con `second_order`, desde que lo admiten las láminas (`516a9099`, 2026-12-25). `linearStatic`, `pDeltaCombinations`, la construcción por etapas y el primer orden restaban `ε₀` y estaban bien.

El error de `N` es siempre `D ε₀`, es decir `EαΔT h/(1 − ν)` por ancho:

| Franja de 4 × 0,5 × 0,1 m, `E = 30 GPa`, `ν = 0`, `α = 1e-5`, 1 Pa | Antes | Ahora | Exacto |
| --- | --- | --- | --- |
| Libre, 50 K: `N`, N/m | +1 499 251 | 0 | 0 |
| Libre, 50 K: flecha / exacta, cuadriláteros y triángulos | 0,504 | 0,995 y 1,0006 | 1 |
| Sujeta, 3 K: `N`, N/m | 0 | −90 000 | −90 000 |
| Sujeta, 3 K: flecha, 1e-6 m, cuadriláteros y triángulos | 1,3266 y 1,3341 | 1,4086 y 1,4171 | 1,41626 |

Libre, la tracción falsa da rigidez. Sujeta es lo peligroso: no se veía la compresión del calor, ni por tanto la rigidez que quita ni el pandeo.

Ahora `ε₀` se resta en cada punto, antes de la ley, también en `reinforced`: hormigón y barras ven la misma `α`, así que una dilatación libre no fisura. Losa sujeta en todo su borde, 20 K: `N = −EαΔT h/(1 − ν)` y `M = 0` en cada paso de los tres métodos.
