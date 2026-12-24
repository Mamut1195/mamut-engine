# Bitácora de sala limpia · ENG-GEO-008

- Ticket / PR: MAM-1055, capacidad portante última de zapatas superficiales. Sin PR.
- Autor: Amp, subagente · 2026-12-24.
- Rol: implementador.
- Contrato implementado: módulo `bearing` de `engine-geo` (`crates/engine-geo/src/bearing.rs` y `bearing/{terzaghi,meyerhof,hansen,vesic}.rs`).
- Fuentes permitidas usadas (todas leídas; dominio público salvo la 2):
  1. USACE EM 1110-1-1905, *Bearing Capacity of Soils*, 30 oct 1992. URL oficial: https://www.publications.usace.army.mil/portals/76/publications/engineermanuals/em_1110-1-1905.pdf (el servidor niega la descarga directa; texto leído con el lector web). PDF idéntico de Wayback: https://web.archive.org/web/2017id_/http://www.publications.usace.army.mil/Portals/76/Publications/EngineerManuals/EM_1110-1-1905.pdf, del que se renderizaron las páginas 1-13, 4-1 a 4-9 y 4-22 a 4-30. Se tomaron la ecuación 4-1, las ecuaciones 1-6 y 1-7, las tablas 4-1 a 4-6, la definición de zapata continua (§1-2c) y los ejemplos §4-5a, b y c.
  2. J. Brinch Hansen, *A revised and extended formula for bearing capacity*, Danish Geotechnical Institute Bulletin 28, 1970: https://www.geo.dk/media/1431/geodgibulletinno28.pdf. Se tomaron las ecuaciones 2 a 4, 5 a 10, 11 a 16, 17 a 25, 28 a 31 y 36, y la regla de β < φ.
  3. USACE (R. L. Mosher y M. E. Pace), manual de usuario de CBEAR (Instruction Report K-82-7), en su reedición de la FHWA: https://highways.dot.gov/media/111086. Se tomaron la tabla 3 (factores de Vesic 1975), la tabla 2 (Meyerhof 1963) y el ejemplo 5 del apéndice B.
  4. Solo extractos de búsqueda, sin leer el documento entero: informe del DOT en https://rosap.ntl.bts.gov/view/dot/59858/dot_59858_DS1.pdf (ec. 7.58, `m = m_L cos²θ + m_B sin²θ`); EM 1110-1-1905 de 2025 en https://publibrary.sec.usace.army.mil/ (tablas 5-3 y 5-4: `b_c = b_q − (1 − b_q)/(N_c tanφ)`, `i_c = 1 − n·H/(c B'L' N_c)` y `n` según la dirección); UFS 3-220-20 en https://www.wbdg.org/FFC/DOD/UFC/ufs_3_220_20_2026.pdf (factores de inclinación de Meyerhof al cuadrado para todo φ).
- Conocimiento general, no verificado en su fuente original: los artículos de Meyerhof (1953, 1963), Vesic (1973, 1975) y el libro de Bowles (1988) no se abrieron. Lo que se atribuye a ellos viene de las fuentes 1 a 4. La relación de estados correspondientes de Caquot, `ζ_c = ζ_q − (1 − ζ_q)/(N_q − 1)`, es conocimiento general y además se deduce de la ecuación 6 de Hansen.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica y contra los ejemplos publicados, en `crates/engine-geo/tests/bearing.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Problema

Dada una zapata con área efectiva `B'·L'` (la reducción por excentricidad la hace quien llama), profundidad `D`, suelo con `c`, `φ` y `γ'`, sobrecarga efectiva `σ'_D` y una carga con componente vertical `Q` y horizontales en `B'` y en `L'`, calcular la presión última

`q_u = c N_c ζ_c + ½ γ' B' N_γ ζ_γ + σ'_D N_q ζ_q` (EM 1110-1-1905, ec. 4-1)

con cuatro métodos separados, sin mezclar sus `N_γ` ni sus factores, y devolver los tres términos y todos los factores. Unidades: Pa, N, m, N/m³ y rad. Sin coeficientes de seguridad.

## 2. Solución

Un rasgo `Method` con `name()` y `capacity(&Case) -> EResult<Capacity>`, y cuatro tipos: `Terzaghi`, `Meyerhof`, `Hansen` y `Vesic`. Todos reciben el mismo `Case` (`Footing`, `Soil` y `Load`) y devuelven el mismo `Capacity`, con `ultimate`, `cohesion_term`, `overburden_term` y `weight_term`, los `Factors` (`bearing`, `shape`, `depth`, `inclination`, `base` y `ground`, cada uno con `cohesion`, `overburden` y `weight`) y la `Combination`. Para añadir un método basta con un tipo nuevo que implemente el rasgo.

Factores comunes: `N_q = e^{π tanφ} tan²(45° + φ/2)` y `N_c = (N_q − 1) cotφ` (Prandtl, Hansen 1970, ecs. 2-3; tabla 4-4). Con `φ = 0` hay una rama propia: `N_c = π + 2` y `N_q = 1` exactos. `N_q − 1` se calcula como `[(e^{π tanφ} − 1)(1 + sinφ) + 2 sinφ]/(1 − sinφ)` con `exp_m1`, sin cancelación cerca de cero: `N_c = π + 2 + (π²/2 + 2π + 2)φ + O(φ²)`. La relación `k`: `D/B` hasta 1 y `atan(D/B)` después (Hansen, ecs. 28-31), con el ancho total `B`, como en el ejemplo §4-5c (`k = 2,26/3`).

### Terzaghi (tablas 4-1 y 4-2, ec. 4-3)

`N_q = a²/(2 cos²(45° + φ/2))`, `a = e^{(3π/4 − φ/2) tanφ}`; `N_c = (N_q − 1) cotφ`, que tiende a `1,5π + 1 = 5,712`. `N_γ` no tiene forma cerrada (Bowles lo recalculó desde los valores de Terzaghi): se interpola linealmente en la tabla 4-1, entre 0° y 50°. Forma: faja `ζ_c = ζ_γ = 1`; cuadrada `ζ_c = 1,3`, `ζ_γ = 0,8`; `ζ_q = 1`. La faja es `L' ≥ 10 B'` (§1-2c) y la cuadrada `L' = B'` con tolerancia relativa 1e-9. Rechaza la carga inclinada, la base inclinada, el terreno en pendiente, `D > B` y los rectángulos intermedios. La tabla 4-2 también trae la zapata circular, que no se implementa.

### Meyerhof (tablas 4-3 y 4-4)

`N_γ = (N_q − 1) tan(1,4φ)`. Con `N_φ = tan²(45° + φ/2)`: `ζ_cs = 1 + 0,2 N_φ B'/L'`, `ζ_qs = ζ_γs = 1 + 0,1 N_φ B'/L'`; `ζ_cd = 1 + 0,2 √N_φ D/B`, `ζ_qd = ζ_γd = 1 + 0,1 √N_φ D/B`. Para `0 < φ ≤ 10°`, los factores de `q` y `γ` se interpolan linealmente entre 1 y su valor en 10°. Inclinación: `θ = atan(T/Q)` con la resultante horizontal `T`, en cualquier dirección; `ζ_ci = ζ_qi = (1 − θ/90°)²`, `ζ_γi = (1 − θ/φ)²` o 0 si `θ > φ`, y 1 con `φ = 0`. Siempre producto. Rechaza la base inclinada y el terreno en pendiente.

### Hansen (tablas 4-4 y 4-5; Hansen 1970)

`N_γ = 1,5 (N_q − 1) tanφ`. Para `φ > 0`, con `χ = T/(Q + B'L' c_a cotφ)`:

| factor | c | γ | q |
|---|---|---|---|
| forma | `1 + N_q B'/(N_c L')` | `1 − 0,4 B'/L'` | `1 + (B'/L') tanφ` |
| profundidad | `1 + 0,4k` | 1 | `1 + 2 tanφ (1 − sinφ)² k` |
| inclinación | de `ζ_qi` | `[1 − (0,7 − δ°/450°) χ]⁵` | `[1 − 0,5 χ]⁵` |
| base | de `ζ_qδ` | `e^{−2,7 δ tanφ}` | `e^{−2 δ tanφ}` |
| terreno | de `ζ_qβ` | `(1 − 0,5 tanβ)⁵` | `(1 − 0,5 tanβ)⁵` |

"De `ζ_q`" significa `ζ_q − (1 − ζ_q)/(N_q − 1)`. Con `φ = 0` las correcciones de la cohesión se suman (Hansen, ec. 7): `c N_c (1 + s'_c + d'_c − i'_c − b'_c − g'_c)`, con `s'_c = 0,2 B'/L'`, `d'_c = 0,4k`, `i'_c = 0,5 − 0,5 √(1 − T/(B'L' c_a))` (ec. 8), `b'_c = 2δ/(π + 2)` y `g'_c = 2β/(π + 2)` (ecs. 11-12). En la salida aparecen como `1 + s'_c`, `1 + d'_c`, `1 − i'_c`, `1 − b'_c` y `1 − g'_c`, y `Combination::Sum` lo indica. La carga horizontal debe ir según `B'`. Con base inclinada debe apuntar hacia `+B`, el lado hacia el que sube la base. La base no debe deslizar: `T ≤ Q tanφ + B'L' c_a`.

### Vesic (tablas 4-4 y 4-6; CBEAR, tabla 3)

`N_γ = 2 (N_q + 1) tanφ`; con `φ = 0`, `N_γ = −2 sinβ`. Forma y profundidad como Hansen. Para `φ > 0`: `ζ_qi = (1 − χ)^m`, `ζ_γi = (1 − χ)^{m+1}`, `ζ_qδ = ζ_γδ = (1 − δ tanφ)²` y `ζ_qβ = ζ_γβ = (1 − tanβ)²`. Los factores de cohesión de inclinación, base y terreno salen de los de `q` como en Hansen. `m = m_B cos²θ + m_L sin²θ`, con `θ` la dirección de la carga horizontal medida desde el eje de `B'`, `m_B = (2 + B'/L')/(1 + B'/L')` y `m_L = (2 + L'/B')/(1 + L'/B')`. Con `φ = 0`, suma: `s'_c` y `d'_c` como en Hansen, `i'_c = m T/(B'L' c_a N_c)`, y `b'_c` y `g'_c` como en Hansen. Exige `tanβ ≤ 1`, `δ tanφ ≤ 1` y `χ ≤ 1`, para que los corchetes no cambien de signo, y que la base no deslice.

### Comprobaciones comunes

Datos finitos (`ENG-E-0008`); `B' > 0`, `L' ≥ B'`, `B ≥ B'`, `D ≥ 0`, `δ, β ≥ 0`, `δ + β ≤ 90°`, `c ≥ 0`, `0 ≤ φ ≤ 50°` (las tablas terminan en 50°), `γ' ≥ 0`, `σ'_D ≥ 0`, `0 ≤ c_a ≤ c` y `Q > 0` (`ENG-E-0010`). Hansen y Vesic exigen además `β < φ` si `φ > 0`. Si los factores dan una presión total negativa, el resultado es `ENG-E-0010`. Cada rechazo por cobertura nombra los métodos que sí cubren el caso.

### Nivel freático (`weight_unit_weight`)

EM 1110-1-1905 §1-4d y ec. 1-6. La rotura llega a `H = B tan(45° + φ/2)` bajo la base, como en los ejemplos. Con agua a `d_w` bajo la base: si `d_w ≥ H`, `γ` húmedo; si `0 < d_w < H`, `γ − γ_w + (d_w/H) γ_w`; si `d_w ≤ 0`, `γ − γ_w`. La regla es continua. Como en el manual, el suelo pesa lo mismo encima y debajo del agua. La sobrecarga con agua sobre la base (ecs. 1-7) la calcula quien llama, porque `σ'_D` es un dato.

## 3. Diferencias entre versiones y erratas

| tema | versiones | se implementa | por qué |
|---|---|---|---|
| `N_γ` | Meyerhof `(N_q−1)tan1,4φ`; Hansen 1970 `1,5(N_q−1)tanφ` (Hansen 1961: `1,8`); Vesic `2(N_q+1)tanφ` (otras publicaciones usan `2(N_q−1)tanφ`); Terzaghi tabulado | cada uno el suyo, según la tabla 4-4 o la 4-1 | son métodos distintos: en 34°, 31,15 (Meyerhof) frente a 41,06 (Vesic) |
| `ζ_qs` de Hansen | EM: `1 + (B'/L') tanφ`; Hansen 1970, ec. 18: `1 + sinφ B/L` | EM | el ejemplo §4-5b da 1,289 con `tanφ`; con `tanφ`, la `ζ_cs` de la tabla es exactamente su estado correspondiente |
| forma con inclinación en Hansen | Hansen 1970, ecs. 20-25: acopladas con `i_B`, `i_L`; EM: independientes y multiplicadas | EM | los ejemplos §4-5b multiplican forma e inclinación |
| `ζ_cd` | EM: `1 + 0,4k`; Hansen 1970, ec. 6, y CBEAR: estados correspondientes de `ζ_qd` | EM | es la fuente primaria; las dos coinciden cuando φ tiende a 0 (`2k/(π+2) ≈ 0,389k`) |
| exponente de inclinación de Hansen | 5 (Hansen 1970, ecs. 9-10; tabla 4-5); de 2 a 5 (EM §4-3a, para muros, según Bowles) | 5 | el valor de Hansen; los muros no son el caso de este módulo |
| `c` o `c_a` en `χ` | Hansen 1970 usa `c`; EM usa `c_a ≤ c` | `c_a` | el EM es la fuente primaria; con `c_a = c` se recupera Hansen |
| `m` de Vesic | EM: `m_B` o `m_L` según el eje; informe del DOT y EM 2025: `m_L cos²θ + m_B sin²θ` | la mezcla por dirección | coincide con la tabla 4-6 en cada eje y cubre la carga oblicua |
| exponente de `ζ_γi` en Vesic | `m + 1` (tabla 4-6, ec. 7.57 del informe del DOT); en el OCR de CBEAR se lee `m − 1` | `m + 1` | dos fuentes legibles dicen `m + 1` |
| base inclinada y pendiente en Meyerhof | CBEAR (tabla 2) las aplica; el EM, tabla 4-3, no | se rechazan | se sigue la tabla 4-3 |
| constantes en grados | EM: `0,047δ°`, `0,035δ°`, `0,017δ°`, `δ/147` y `δ/147,3` | en rad: `2,7δ`, `2δ`, `δ` y `2δ/(π+2)` | son redondeos de `π/180` y de `(π+2)/2` rad = 147,31° |
| `H` con la carga según `L'` en Hansen | EM, §4-2d(3): usar `W` en el término de peso | se rechaza | leída al pie de la letra, el término de peso crece sin límite con `L'/B'`; Hansen 1970, ec. 36, solo usa `L` cuando `L i_γL < B i_γB` |
| excentricidad e inclinación juntas | nota de las tablas 4-3, 4-5 y 4-6: no usar a la vez | no se impone | los propios ejemplos §4-5b multiplican forma e inclinación; con `B'` y `L'` ya reducidos, el módulo no sabe si hubo excentricidad |

Erratas aparentes del EM 1110-1-1905, con la evidencia de cada una:

1. Tablas 4-5 y 4-6, `ζ_cβ` y `ζ_cδ` para `φ > 0`: `ζ_q − (1 − ζ_q)/147,3`. El 147,3 es la constante en grados de la rama `φ = 0` y no tiene sentido aquí. La tabla 3 de CBEAR, el EM de 2025 (tabla 5-3) y la ecuación 6 de Hansen dan `N_c tanφ = N_q − 1`. Con `N_q − 1`, el factor de base tiende a `1 − 2δ/(π+2)` cuando φ → 0, igual que la rama `φ = 0`. Se implementa `N_q − 1`.
2. Tabla 4-6, `ζ_ci` para `φ = 0`: `[1 − mT/(A c_a N_c)]` dividido entre 2. CBEAR y el EM de 2025 dan `1 − m H/(B'L' c N_c)` sin dividir, y es el límite de la rama `φ > 0` cuando φ → 0. Sin el 2 hay continuidad; con él, el factor saltaría a cerca de 0,5. Se implementa sin el 2.
3. Tablas 4-5 y 4-6, columna `φ = 0`: mezclan formas aditivas (`0,2 B'/W'`, `0,4k` y la `i'_c` de Hansen) con multiplicativas (`1 − β/147,3`, `1 + 0,4K`). Multiplicada como dice la ec. 4-8a, `ζ_cs = 0,2 B'/W'` daría 0,2 para una zapata cuadrada. Se resuelve con la ec. 7 de Hansen: todas aditivas.
4. Tabla 4-3, `ζ_ci` y `ζ_qi` para `φ = 0`: `1 − θ/90` sin cuadrado, frente a `(1 − θ/90)²` para `φ > 0`. Eso da un salto en φ = 0. La tabla 2 de CBEAR y el UFS 3-220-20 dan el cuadrado para todo φ. Se implementa el cuadrado.
5. Tabla 4-4, `N_γ` de Hansen en 48°: dice 368,88, pero `1,5 (N_q − 1) tanφ` da 368,67, incluso con el `N_q = 222,30` de la propia tabla. Las demás filas difieren a lo sumo en una unidad de la última cifra (la tabla trunca algunos valores) o en 3e-5 relativo por encima de 100.
6. Tabla 4-1, `N_c` en 0°: dice 5,70; el valor exacto es `1,5π + 1 = 5,712`.
7. Ejemplo §4-5c: en el texto Vesic da `q_u = 2,94` ksf, pero la tabla resumen dice 3,94. Su neto, 2,67 = 2,94 − 0,27, confirma 2,94. Hansen da 2,54 en el texto y 2,55 en la tabla.
8. Ejemplo §4-5c: usa `H = 3 × 1,73 = 5,2` ft, con `tan 60°`, aunque φ = 26°, donde `tan 58° = 1,60` y `H = 4,80` ft. Su `γ'_H = 0,081` es el valor para 30°; con 26° sale 0,0822.
9. Ejemplo §4-5b: `θ = cos⁻¹(10/10,2) = 11,4°`, porque redondea `R`; el exacto es `atan(0,2) = 11,31°`. Vesic redondea `m = 5/3` a 1,67.

## 4. Comprobaciones

En `crates/engine-geo/tests/bearing.rs` hay 22 pruebas, todas por la API pública. Los valores marcados "source" están impresos en las fuentes; los demás se calculan en la prueba con las fórmulas cerradas.

- Prandtl con `φ = 0`: `N_c = π + 2` y `N_q = 1` exactos (`assert_eq`) en Meyerhof, Hansen y Vesic; Terzaghi `1,5π + 1`. Continuidad para φ entre 1e-12 y 1e-5, con la serie deducida a mano.
- `N_q` y `N_c` en 3°, 17°, 26,5°, 38° y 49° contra la fórmula cerrada, a 1e-13 relativo.
- Tabla 4-4 completa (26 filas, 0° a 50°) y tabla 4-1 completa (28 filas), con la tolerancia de su redondeo; interpolación de `N_γ` de Terzaghi en 31° y 34,25°.
- Ejemplo §4-5a: Terzaghi 8 ksf (5,7 × 1,4 = 7,98) y Meyerhof 7,196 ksf. La diferencia se debe al redondeo de `N_c` a 5,7 y a 5,14.
- Ejemplo §4-5b, factor por factor y `q_u`: Meyerhof 5,25 (0,5 %: el redondeo de θ baja `ζ_γi` un 1 % y la fuente imprime `ζ_γ = 0,49`), Hansen 4,69 (±0,005) y Vesic 5,86 (±0,005).
- Ejemplo §4-5c: Hansen 2,54 (±0,005). Para Vesic, la base multiplica los dos términos, así que la `q_u` de la fuente es la nuestra por el cociente entre su `ζ_δ` con 0,017 y el nuestro; da 2,94 (±0,005), y la nuestra sin corregir difiere un 0,26 %.
- CBEAR, ejemplo 5 (Vesic): `ζ_qδ = 0,7565`, `ζ_cδ = 0,7387`, `ζ_qβ = 0,5625` y `ζ_cβ = 0,5306`, a 1e-4.
- Nivel freático: el ejemplo §4-5b da 0,0795, redondeado a 0,08 en la fuente; para §4-5c se muestran la errata de la tangente y la continuidad en `0` y en `H`.
- Límite de faja con `L'/B' = 1e7`: Meyerhof, Hansen y Vesic coinciden con la faja calculada a mano a 1e-6. Terzaghi, con `L' = 10B'` y con la cuadrada.
- Inclinación por los dos lados y en los dos ejes: Meyerhof da lo mismo con `±H_B` y `±H_L`; Hansen, con `±H_B`, y rechaza `H_L`; Vesic usa `m_B` o `m_L` según el eje, con los dos signos, y la mezcla `cos²/sin²` en una carga a 30°.
- `φ = 0` aditivo en Hansen y en Vesic (con `N_γ = −2 sinβ`), calculado a mano. Continuidad en φ → 0 donde existe (`ζ_ci` de Vesic, `ζ_cδ` de los dos, `ζ_cd`), y su ausencia comprobada donde no existe (`ζ_cs`, y `ζ_ci` de Hansen).
- Interpolación de Meyerhof en 4° y a ambos lados de 10°.
- Cada error: 16 datos inválidos por método, más infinito y desbordamiento (`ENG-E-0008`); cada rechazo por cobertura con los nombres de los métodos; los dos lados de cada límite (deslizamiento, `D = B`, `L' = 10B'`, `L' = B'`, `β = φ`, `tanβ = 1` y `tanβ = 2`); `χ > 1`; total negativo; errores del ayudante de agua.

## 5. Límites

- Rotura general por corte. No hay rotura local ni punzonamiento (ec. 4-9 y factores de rigidez), ni estratos de distinta resistencia, ni efectos sísmicos.
- Terzaghi solo cubre la faja y la cuadrada; no implementa la circular.
- Hansen solo admite carga horizontal según `B'`. La fórmula general de Hansen (ec. 36, con dos juegos de factores) no se implementa.
- La base inclinada y la pendiente actúan según `B`. La pendiente se supone hacia el lado de la rotura, y los factores no cambian con el sentido de la carga, salvo el `δ` de `ζ_γi` en Hansen.
- La interpolación de `N_γ` de Terzaghi hereda las irregularidades de la tabla, por ejemplo entre 40° (100,4) y 42° (180).
- Los factores de profundidad suponen que el suelo sobre la base resiste como el de abajo (Hansen, §9). Si no es así, quien llama debe poner `D = 0` y dar `σ'_D`.
- Con `φ = 0` y pendiente, los factores de `q` y `γ` son los de la tabla, sin separar casos (`(1 − 0,5 tanβ)⁵` y `(1 − tanβ)²`).
