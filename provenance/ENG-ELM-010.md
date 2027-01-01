# Bitácora de sala limpia · ENG-ELM-010

- Ticket / PR: MAM-1055, barra plana de fibras `frame2d.fiber`. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-23 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: elemento `element/1` de kind `frame2d.fiber`, con `Element::section_states`. `engine-input/1` gana `fibers` en la sección y `results/1`, `sections` en la barra.
- Fuentes permitidas usadas: `docs/AXES_CONVENTION.md`, `ENG-ELM-007`, `ENG-ANL-007`, `ENG-ANL-008` y el código de este repositorio. No se abrió ningún libro, artículo ni página externa.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-elements-frame/tests/fiber.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Equilibrio

La barra parte del equilibrio, sin suponer una forma para sus deformaciones. Con `ξ = x/L`, las acciones de extremo `N`, `Mi`, `Mj` y las cargas del vano dan en cada sección

`N(ξ) = N + Nq(ξ)`, `M(ξ) = (ξ − 1) Mi + ξ Mj + N(ξ̄) w(ξ) + Mq(ξ)`,

con `w` la flecha desde la cuerda y `N(ξ̄)` el axil medio. Las incógnitas son `ε0` y `κ` en siete secciones de Lobatto y las tres acciones. En cada sección, las fibras resisten `N(ξ)` y `M(ξ)`; a lo largo de la barra,

`∫ ε0 dx + ½ ∫ w′² dx = e`, `∫ (ξ − 1) κ dx = θi`, `∫ ξ κ dx = θj`,

con `e`, `θi`, `θj` el alargamiento y los giros respecto a la cuerda. Con segundo orden, `e` incluye `½ L ψ²`, con `ψ` el giro de la cuerda. Resultan P-Δ y P-δ con giros moderados.

Los puntos de Lobatto son `±1`, `0` y las raíces de `P₆′`; en `[0, 1]` pesan `1/42`, `(124 ∓ 7√15)/700` y `128/525`. Incluyen los extremos, donde suele estar el mayor momento.

## 2. Flecha

`w″ = κ` con `w = 0` en los extremos. `κ` se interpola con las cinco secciones interiores: una rótula en el extremo gira la cuerda, y no dobla la barra. Con las siete, la rótula plástica daba un 1,35 % de error; con las cinco, menos del 1 %.

## 3. Cargas del vano

Siete puntos no integran bien una carga que empieza, acaba o actúa entre ellos. La diferencia con la integral por tramos, exacta, se suma como deformación elástica. Con fibras elásticas la barra es la de Euler con cualquier carga.

## 4. Longitud de aplastamiento

Donde el hormigón se degrada, la deformación se concentra en una sección. Si esa sección representa una longitud que cambia con la malla, también cambia lo que resiste la barra. La rama descendente se estira para que el acortamiento que aplasta el hormigón sea siempre el de `crushing_length`, `Lc`:

`ecu′ = ec0 + (ecu − ec0) · max(1, Lc/(peso · L))`.

Por defecto `Lc` es el canto de la sección. **Es una elección propia, sin fuente externa**, del orden de la zona que se daña en una columna. El usuario puede dar otra. La rama no se acorta. En los extremos, que pesan `1/42`, eso solo contaría en barras de más de 42 `Lc`. En una sección interior, que pesa hasta 0,24, la zona aplastada es la que la sección representa cuando supera `Lc`. El efecto medido está en §8.

## 5. Solución interna

Newton sobre las 17 incógnitas, escaladas con `EA` y `r = √(EI/EA)`.

- Cada corrección se alarga o se acorta hasta donde las fuerzas sin equilibrar dejan de trabajar sobre ella: el mínimo de la energía en esa dirección. Exigir que el residuo baje se estanca en los quiebros de las fibras.
- Si la rigidez es singular o negativa, se le suma una parte de la elástica, de 1e-4 a 1, solo para calcular la corrección.
- Con segundo orden, si falla, se resuelve antes sin la flecha y se sigue desde ahí.
- La tangente que se entrega lleva 1e-8 de la rigidez elástica en las secciones que han perdido más de la mitad. Sin ella, una sección agrietada y sin fuerzas, como la de un apoyo articulado, sería un mecanismo.

Saltos desde el reposo hasta giros de 0,02 al azar, en una barra de hormigón armado: 0 fallos de 1000 sin segundo orden y 1 de 1000 con él.

`K = Bᵀ F⁻¹ B + N̄ L ∂ψ/∂u ∂ψ/∂uᵀ`, con `F⁻¹` la derivada de las tres acciones respecto a `e`, `θi`, `θj`, que da la misma factorización.

La historia es la de las 17 incógnitas y la de las siete secciones.

## 6. Comprobaciones

- Tangente contra diferencias finitas, en una barra agrietada y plastificada desde el reposo, con armadura distinta en cada cara.
- Con fibras elásticas, la rigidez, las cargas del vano y los brazos rígidos son los de la barra de Euler.
- El diagrama de segundo orden cierra en los dos extremos.
- Viga apoyada agrietada con una sola capa de armadura: `q L²/8` en el centro.
- Columna de hormigón con 1, 2, 5 y 12 barras: diferencias menores que el 3 %.

## 7. Límites

Solo en el plano. Sin deformación por cortante, liberaciones, Winkler, masa ni rigidez geométrica por separado, así que no entra en los análisis lineales. Entre las secciones, el diagrama sale del equilibrio, pero la fluencia solo se mira en las siete.

## 8. Por qué no se divide por dentro

`member_parts` (`ENG-ELM-011`) corrige barras cuya flecha entre nudos no cuenta. Aquí ya cuenta: es la `w` de §1. Error del momento en el centro con carga repartida y material elástico, frente a la viga-columna exacta:

| Axil / carga de Euler | Articulada, 1 barra | Empotrada, 1 barra | Empotrada, 2 barras |
| --- | --- | --- | --- |
| 0,3 | 0,000 % | 0,005 % | 0,000 % |
| 0,6 | 0,000 % | 0,063 % | 0,000 % |
| 0,9 | 0,001 % | 0,642 % | 0,000 % |

Columna articulada de hormigón de 0,4 × 0,4 m con carga excéntrica, que se aplasta en el centro del vano. Carga máxima, kN:

| Longitud, m | Excentricidad, m | 1 barra | 2 | 5 | 16 |
| --- | --- | --- | --- | --- | --- |
| 3 | 0,04 | 3942 | 3959 | 4034 | 4076 |
| 3 | 0,12 | 2378 | 2435 | 2477 | 2549 |
| 6 | 0,04 | 3541 | 3545 | 3553 | 3559 |
| 6 | 0,12 | 1993 | 1995 | 2001 | 2020 |
| 10 | 0,04 | 2474 | 2474 | 2473 | 2474 |
| 10 | 0,12 | 1248 | 1248 | 1248 | 1248 |

Una barra da la carga menor, hasta un 4 % por debajo de cinco y un 7 % de dieciséis. Después del máximo la resistencia sí depende de la división, y dividir no ayuda a seguirla: con 3, 8 o 16 barras, la curva de tres de las seis columnas se detiene; con una llega siempre al final. Script de medida, fuera del repositorio.

## 9. Temperatura

Desde 2027-01-01. Es la de [ENG-ELM-016](ENG-ELM-016.md), sección 6, en un plano.
