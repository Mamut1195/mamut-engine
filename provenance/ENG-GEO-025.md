# Bitácora de sala limpia · ENG-GEO-025

- Ticket / PR: MAM-1055, del ensayo de campo o de laboratorio al dato de cálculo. Sin PR.
- Autor: Amp, subagente · 2026-12-27.
- Rol: implementador.
- Contrato implementado: módulo `soil_tests` de `engine-geo` y método `soilTests` de `engine-api`.
- Fuentes permitidas usadas: las de la tabla.
- Derivaciones propias: las de cada sección.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: cuentas independientes, rectas y círculos exactos, en `crates/engine-geo/tests/soil_tests.rs`, y `crates/engine-api/tests/soil_tests.rs` para la conexión.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

| Fuente | Qué se tomó |
| --- | --- |
| Robertson y Cabal, *Guide to Cone Penetration Testing*, 7.ª ed. (2022), <https://www.cpt-robertson.com/PublicationsPDF/CPT-Guide-7th-Final-SMALL.pdf>, págs. 36 a 67 | Correcciones y normalización del cono, y todas las correlaciones del cono menos dos. |
| Robertson, *In Situ Testing Guide* (2022), <https://www.cpt-robertson.com/PublicationsPDF/In-Situ-Testing-Guide-2024.pdf>, págs. 67 a 73 | Ángulo de Hatanaka y Uchida, y densidad relativa de Kulhawy y Mayne por golpes. |
| Wair, DeJong y Shantz, PEER 2012/08, <https://peer.berkeley.edu/sites/default/files/webpeer-2012-08-bernard_r._wair_jason_t._dejong_and_thomas_shantz.pdf>, tablas 4.11 y 5.3 y capítulo 6 | Velocidad de corte por golpes, la de Mayne por el rozamiento del cono, y la resistencia de Dickenson. |
| SCDOT, *Geotechnical Design Manual*, cap. 7 (2022), <https://www.scdot.org/content/dam/scdot-legacy/business/pdf/geotech/2022-by-chapter/Chapter07-Geomechanics-12132021.pdf>, ecs. 7-40, 7-47, 7-52, 7-53 y 7-89 y tabla 7-33 | Rango de Hatanaka y Uchida, Jamiolkowski, Sorensen y Okkels, Tiwari y Ajmera, y Hardin. |
| SCDOT, el mismo manual, cap. 6, <https://www.scdot.org/content/dam/scdot-legacy/business/pdf/geotech/2022-by-chapter/Chapter06%20-%20Material%20Description,%20Classification,%20Logging%20-%2002082022.pdf>, figs. 6-3 a 6-9 | Árboles del sistema unificado con sus nombres, e índice de grupo de AASHTO. |
| Hoja de clasificación de FDOT, <https://bqa.fdot.gov/api/v1/storage/blob?id=44975/BLOB/f8033053-1f75-4e0a-97aa-88bbfcac0ae4>, y manual geotécnico de Illinois, <https://idot.illinois.gov/content/dam/soi/en/web/idot/documents/doing-business/manuals-guides-and-handbooks/highways/materials/geotechnical-manual.pdf>, apartado 5.5.5, leídas en extracto | Línea A, límites de cada símbolo, tabla de AASHTO y el orden de izquierda a derecha. |
| Caltrans, *CPT Design Parameter Correlations* (2023), <https://dot.ca.gov/-/media/dot-media/programs/engineering/documents/geotechnical-services/202309-gm-cptdesignparameters-a11y.pdf>, págs. 6 y 7, leídas en extracto | Ángulo de Robertson (2010) con el factor `Kc` de Robertson y Wride. |
| Las de [ENG-GEO-018](ENG-GEO-018.md): Youd et al. (2001) y Boulanger e Idriss (2014) | Factores de varillaje y sondeo de Skempton, y correcciones por la sobrecarga. |

Los artículos originales de cada correlación no se leyeron: se citan por la fuente que las reproduce. No se pudieron leer GEC 5, GEC 13 ni NHI-06-088 de FHWA. Las relaciones de fase, el ajuste por mínimos cuadrados y las rectas de Mohr-Coulomb son conocimiento general y se deducen abajo.

## 1. Una sola versión de cada fórmula

Licuefacción y pilotes corregían SPT y CPT por su cuenta. Ahora toman de `soil_tests::spt` y `soil_tests::cpt` la corrección de Liao y Whitman, la iterada de Boulanger e Idriss, el exponente por pasos de Robertson y Wride, el índice de comportamiento, `Kc` y `qE`. Un barrido de 32 214 combinaciones de tensión, punta, golpes, rozamiento y finos, más un cono con Eslami y Fellenius, da los mismos 644 357 números, bit a bit, que el código anterior. El barrido incluye 800 casos de arena limosa con índice sobre 2,6, que siguen siendo arena: solo el exponente 1 hace de un suelo una arcilla.

El exponente de `soilTests` es el de Robertson (2009), `n = 0,381·Ic + 0,05·σ'v/pa − 0,15 ≤ 1`, resuelto con su índice. No es el de la licuefacción, que va con la curva a la que se ajustó.

## 2. Fórmulas

### Fases

De `S·e = w·Gs`, `γd = Gs·γw/(1 + e)` y `γ = γd·(1 + w)`, tres datos que no se repitan dan los demás. De los 20 tríos posibles, 18 lo hacen; los otros dos (`w`, `γ` y `γd`; y `γd`, `Gs` y `e`) son una misma relación y se rechazan. Una saturación sobre 1 es un error con su causa.

### Clasificación

La curva es recta entre tamices con el logaritmo del tamaño. Lo que pasa de 75 mm se descuenta. `Cu = D60/D10` y `Cc = D30²/(D10·D60)`. Línea A: `IP = 0,73·(LL − 20)`. Si faltan finos para hallar `D10` en un suelo con 12 % de finos o menos, es un error que pide el hidrómetro, no un símbolo a ojo. AASHTO redondea a enteros los porcentajes antes de la tabla, y su índice es `(F − 35)·[0,2 + 0,005·(LL − 40)] + 0,01·(F − 15)·(IP − 10)`, con solo la segunda parte en A-2-6 y A-2-7.

### Golpes

`N60 = N·(ER/0,6)·CB·CR·CS`.

| Nombre | Da | Fórmula | Rango que dice |
| --- | --- | --- | --- |
| `hatanaka_uchida` | φ | `√(15,4·(N1)60) + 20°` | `(N1)60` de 4 a 50 |
| `kulhawy_mayne` | Dr | `Dr² = (N1)60/(CP·CA·COCR)` | Dr ≤ 1 |
| `wair`, `wair_clay`, `wair_sand` | Vs | `30·N60^0,215·σ'v^0,275`, `26·N60^0,17·σ'v^0,32`, `30·N60^0,23·σ'v^0,23`, en kPa | `N60` ≤ 100 |

### Cono

`qt = qc + (1 − a)·u2`, `Fr = fs/(qt − σv)`, `Bq = (u2 − u0)/(qt − σv)`. `A = 10^(0,55·Ic + 1,68)`.

| Nombre | Da | Fórmula | Rango que dice |
| --- | --- | --- | --- |
| `robertson_campanella` | φ | `tan φ = [log(qt/σ'v) + 0,29]/2,68` | `Ic` ≤ 2,6 |
| `kulhawy_mayne_friction` | φ | `17,6° + 11°·log Qtn` | `Ic` ≤ 2,6 |
| `robertson_friction` | φ | `φcv + 15,84°·log(Kc·Qtn) − 26,88°` | `Ic` ≤ 2,6 |
| `mayne_friction` | φ | `29,5°·Bq^0,121·(0,256 + 0,336·Bq + log Qt)` | `Bq` de 0,1 a 1 y φ de 20° a 40° |
| `cone_factor` | su | `(qt − σv)/Nkt`, con el `Nkt` de quien llama | `Ic` > 2,6 y `Nkt` de 10 a 18 |
| `robertson_strength` | su | `Nkt = 10,5 + 7·log Fr` | igual |
| `mayne_peuchen` | su | `Nkt = 10,5 − 4,6·ln(Bq + 0,1)` | `Ic` > 2,6 |
| `kulhawy_mayne_preconsolidation` | σ'p | `0,33·(qt − σv)` | `Ic` > 2,6 y `Qt` < 20 |
| `robertson_yield` | σ'p | `0,33·Qtn^m·σ'v` | sin límite en la fuente |
| `robertson_density` | Dr | `√(Kc·Qtn/350)` | `Ic` ≤ 2,6 y Dr ≤ 1 |
| `robertson_cabal` | γ | `(0,27·log Rf + 0,36·log(qt/pa) + 1,236)·Gs/2,65·γw` | `Ic` ≤ 3,6 |
| `robertson_constrained` | M | `mín(Qt, 14)·(qt − σv)`, o `0,0188·A·(qt − σv)` con `Ic` ≤ 2,2 | `Ic` ≤ 3,6 |
| `robertson_young` | E | `0,015·A·(qt − σv)`, a un 0,1 % de deformación | `Ic` ≤ 2,6 |
| `robertson_velocity` | Vs | `√(A·(qt − σv)/pa)` | sin límite en la fuente |
| `mayne_velocity` | Vs | `118,8·log fs + 18,5`, en kPa | sin límite en la fuente |
| `robertson_blows` | N60 | `(qt/pa)/10^(1,1268 − 0,2817·Ic)` | sin límite en la fuente |

`Kc` es el de Robertson y Wride, que es con el que Caltrans da la fórmula del ángulo; la guía de 2022 trae otro polinomio para el mismo factor. En `robertson_density` se usa también, para que haya un solo `Kc`.

### Muestras y ondas

| Nombre | Da | Fórmula |
| --- | --- | --- |
| `tiwari_ajmera` | Cc | `0,014·IP`, en % |
| `sorensen_okkels`, `sorensen_okkels_low` | φ de arcilla normalmente consolidada | `43° − 10°·log IP` y `39° − 11°·log IP` |
| `jamiolkowski` | su | `0,23·OCR^0,8·σ'v` |
| `hardin` | G0 | `625/(0,3 + 0,7·e²)·OCR^k·√(pa·σ'm)`, `k` entre rectas por el IP |
| `dickenson` | su | `Vs = 23·su^0,475`, en kPa: cuatro arcillas de la bahía de San Francisco |

El módulo `G0 = ρ·Vs²` no es una correlación: sale como calculado.

### Ajustes

Edómetro: mínimos cuadrados del índice de huecos contra `log σ'` en cada rama. La preconsolidación es donde se cortan las dos rectas. Corte directo: `τ = c + σ·tan φ`. Triaxial: `(σ1 − σ3)/2 = c·cos φ + sen φ·(σ1 + σ3)/2`. Se da el coeficiente de determinación de cada recta.

## 3. De dónde viene cada valor

`origin` es `measured`, `assumed` (lo que quien llama marca como supuesto), `calculated` (sale de los datos sin correlación), `fitted` (de una recta) o `estimated`. Un valor estimado lleva `correlation`, `range` e `in_range`; este último falta si la fuente leída no da un límite. Fuera de rango el valor se da igual, marcado. Una correlación nunca se usa sin que se pida, y si le falta un dato es un error que lo nombra.

## 4. Comprobaciones

Cuentas de Python aparte para las 27 correlaciones, con dos conos, uno de arcilla con `u2` y otro de arena: coinciden a 1e-10. Los 18 tríos de fase vuelven a la misma muestra a 1e-9. Diez suelos se clasifican a mano por los dos sistemas, a los dos lados de la línea A. El edómetro y el triaxial se prueban con rectas y círculos exactos, a 1e-9.

## 5. Límites

- No hay correlación de resistencia sin drenaje ni de módulo con el SPT. La guía leída dice que la primera vale poco en arcillas, y la del módulo de Stroud y Butler viene ahí con una errata en sus unidades.
- La construcción de Casagrande no está: depende de cómo se suavice la curva en su punto de más curvatura. El corte de las dos rectas es más simple y suele dar menos si la muestra está alterada.
- Quien llama dice qué lecturas van en cada rama del edómetro.
- La turba no se clasifica: se ve, no sale de los tamices.
- Cada lectura del cono es un ensayo. Las capas finas entre otras más blandas necesitan antes su corrección de punta.
- Todas las correlaciones se dispersan mucho. `in_range` dice si el dato está en su rango, no si el suelo es de los suyos.
