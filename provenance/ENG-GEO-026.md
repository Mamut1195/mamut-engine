# Bitácora de sala limpia · ENG-GEO-026

- Ticket / PR: MAM-1055, drenes verticales, etapas, precarga y compresión secundaria. Sin PR.
- Autor: Amp, subagente · 2026-12-27.
- Rol: implementador.
- Contrato implementado: `consolidation::{VerticalDrains, Lift, Goal, Secondary}` de `engine-geo` y opciones `drains`, `lifts`, `goals` y `secondary` de `consolidation1d`.
- Fuentes permitidas usadas: las de la tabla.
- Derivaciones propias: las de cada sección.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: un ejemplo de proyecto publicado, resuelto a mano por sus autores, y soluciones cerradas, en `crates/engine-geo/tests/consolidation_more.rs`; `crates/engine-api/tests/consolidation_drains.rs` para la conexión.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

| Fuente | Qué se tomó |
| --- | --- |
| Rixner, Kraemer y Smith, *Prefabricated Vertical Drains*, vol. I, FHWA/RD-86/168 (1986), <https://rosap.ntl.bts.gov/view/dot/25323/dot_25323_DS1.pdf>, ecs. 1 a 7 y 29, fig. 8 y apéndice C | Divisor de Barron, término del remoldeo y de la resistencia del dren, diámetro de una banda, suma de los dos drenajes, y el ejemplo de proyecto. |
| [ENG-GEO-006](ENG-GEO-006.md) | La ecuación, la malla y la integración que se amplían. |

Barron (1948) y Hansbo (1979, 1981) no se leyeron: se citan por el manual. La tensión bajo un terraplén, la compresión secundaria y las rampas son conocimiento general y se deducen abajo.

## 1. Drenes

Con deformación igual en toda la celda, el exceso medio alrededor de un dren cumple `du/dt = −8·ch·u/(D²·F)`. Con `ch = kh/(mv·γw)`, en la ecuación de ENG-GEO-006 eso es un sumidero:

    mv·u̇ − ((k/γw)·u′)′ + 8·kh/(γw·D²·F)·u = mv·Δσ̇

`F = n²/(n² − 1)·ln n − (3n² − 1)/(4n²) + (kh/ks − 1)·ln(ds/dw) + π·z·(2L − z)·kh/qw`, con `n = D/dw`.

El sumidero entra con la matriz de masa del elemento, y `F` es la del centro de cada uno. Con un solo suelo y carga súbita, la solución es el producto de la vertical y `e^(−8·ch·t/(D²F))`: es exactamente `1 − U = (1 − Uv)·(1 − Uh)`, la regla del manual. Con varios estratos o rampas la regla deja de valer y la ecuación sigue valiendo.

**Término del dren.** Las ecs. 7 y 29 del manual imprimen `π·z·(L − z)·kh/qw`. El caudal que baja o sube por el dren a la profundidad `z` es el que entra por debajo. Si entra igual en toda la longitud, `Q(z) = q'·(L − z)`, y la pérdida desde la boca es `∫Q/qw = q'·z·(2L − z)/(2·qw)`. Como `q' = π·D²/4·mv·u̇` y el divisor va con `D²/(8·ch)`, queda `π·z·(2L − z)·kh/qw`. Con dos salidas cada mitad es un dren de longitud `L/2`, y `2(L/2) − z = L − z`: es lo que imprime el manual, así que su forma es la de dos salidas. El motor usa la que toca según `drainage`.

## 2. Cargas

Cada `Lift` crece en línea recta entre dos tiempos y puede quitarse entre otros dos. El paso se corta en cada quiebro. Una carga súbita pasa entera al agua, como la del inicio.

**Terraplén.** Una línea de carga `Q` da `2Q·z³/(π·(s² + z²)²)`. Esa es la segunda derivada en `s` de `s/π·atan(s/z)`. El trapecio es suma de cuatro quiebros de `|x|`, luego con media coronación `b`, talud `a` y distancia `x`:

    I = [g(x + a + b) − g(x + b) − g(x − b) + g(x − a − b)]/a,  g(s) = s/π·atan(s/z)

El incremento de presión de agua es todo el `Δσv` elástico. No se usa el coeficiente A de Skempton: en el eje de un terraplén ancho la diferencia es pequeña, y junto al pie, no.

## 3. Metas y compresión secundaria

`goals` mira en cada paso el asiento, el grado o la menor tensión efectiva ganada, e interpola dentro del paso. `degree` es sobre el asiento final con las cargas del final de la historia, que es lo que pide una precarga; `mean_degree`, el de siempre, es sobre las cargas de ese momento.

La secundaria es `Σ Cαε·H·log[(t − t0)/(tp − t0)]` desde el tiempo `tp` en que la primaria llega al grado que se pida. Es la hipótesis A, la que separa las dos.

## 4. Comprobaciones

| Prueba | Referencia | Error |
| --- | --- | --- |
| Apéndice C del manual: 60 ft, `ch = cv = 0,1 ft²/día`, `D = 9,5 ft`, `dw = 0,16 ft` | 689 días para el 89 % | 0,05 % (689,35) |
| El mismo caso, 730 días | producto de Terzaghi y Barron | 7e-5 (0,90257 frente a 0,90250) |
| Tensión bajo su terraplén a 10, 30 y 50 ft | 2,50, 2,35 y 2,20 ksf, leídas por ellos en un gráfico | 0,1 %, 3,1 % y 2,1 % |
| Rampa y escalón que se quita, con flujo radial, remoldeo | exponenciales | 2e-5 |
| Media de la resistencia del dren | `2π·L²·kh/(3·qw)` | 1e-6 |
| Franja, triángulo y carga lejana | fórmulas cerradas | 1e-14 y, lejos, 1e-3 |

Sin las opciones nuevas, los 45 798 valores de 400 casos con una a cuatro capas dan los mismos bits que el código anterior.

La figura 8 del manual pide `D = 1,85 m` para el 90 % en 20 meses con `ch = 1,9 m²/año`. Su propia ecuación 2 da 1,94 m: el 5 % es de leer el gráfico. Por eso la prueba usa el apéndice C y no la figura.

## 5. Límites

- `mv` y `k` no cambian con la tensión. Una carga que pasa de la preconsolidación pide el `mv` medio entre las dos tensiones, y al descargar se usa el mismo `mv`: la hinchazón sale mayor que la real.
- La reducción de `Cα` tras una precarga la pone quien llama.
- La resistencia del dren supone que el agua entra igual en toda la longitud y no baja con el tiempo ni con el asiento.
- Un dren va desde la superficie. No hay drenes que empiecen más abajo ni una celda con vacío; el vacío es una carga más en `lifts` si no se sale del terreno tratado.
- El asiento no baja la carga del terraplén que queda bajo el agua.
