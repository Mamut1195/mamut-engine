# Bitácora de sala limpia · ENG-ANL-022

- Ticket / PR: MAM-1055, envolventes de casos y combinaciones. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: `load_envelopes` en `engine-input/1` y en `results/1`; `RowEnvelope` y `combination::envelope` en `engine-analysis`.
- Fuentes permitidas usadas: ninguna. Es una búsqueda de máximos.
- Derivaciones propias: las de la sección 1.
- Código de terceros copiado: ninguno.
- Validación: `crates/engine-api/tests/load_envelopes.rs` y `crates/engine-analysis/tests/combination.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Qué se guarda

Una envolvente de fuerzas sueltas no sirve para diseñar: el mayor axil y el mayor momento pueden venir de combinaciones distintas. Por cada respuesta de una fila se guardan dos filas, la de su mayor y la de su menor, tal como estaban en la combinación que manda. En un empate exacto manda la primera de `of`.

Se lee de los resultados ya terminados, así que vale igual para `linearStatic`, P-Delta, espectro, historia y no lineales.

- **Barras y bandas.** Una combinación tiene, además de las secciones comunes, aquellas donde giran sus propios diagramas. `stations` compara solo las comunes; `extremes` recorre todas y da su x/L. Un corte dentro de una banda tiene dos secciones en el mismo sitio, antes y después de las cargas de sus nudos: se emparejan por orden.
- **Espectro.** Los extremos de una combinación sísmica no actúan juntos. Se conoce la terna de axil y momentos de `concurrent` (`[N, My, Mz]` en barras y bandas; `[Fz, Mx, My]` en pisos, o `[Fy, Mx, Mz]` en el plano). Lo demás queda en `null`, y no a cero ni con su propio extremo. El mayor se busca solo en `maximum` y el menor solo en `minimum`.
- **Derivas y presiones.** El caso ya trae el mayor y el menor entre sus líneas o nudos; aquí se añade qué combinación lo da.

`combination::envelope`, del núcleo, rechazaba láminas con `ENG-E-0013` y callaba pisos, bandas y suelo. Ahora los cubre, componente a componente.

## 2. Comprobaciones

| Qué | Contra qué | Diferencia |
| --- | --- | --- |
| Edificio con muro, pisos, grupos y banda, cuatro combinaciones con viento en los dos sentidos | Recorrido aparte de cada combinación en la prueba, con la fila entera y la causa | Ninguna |
| Losa sobre el terreno, tres combinaciones y un caso | Igual, con presiones y fuerza del suelo | Ninguna |
| Espectro con dos combinaciones | Igual, y `null` donde no hay terna | Ninguna |
| Viga biapoyada con carga hacia abajo y hacia arriba, en kN y m | `qL²/8`, `qL/2` y `qL³/(24EI)` | Menos de 10⁻⁹ |

## 3. Curva a lo largo de la barra (`stations`)

Los picos de `extremes` ya eran los verdaderos en estático: cada caso y combinación añade las secciones donde giran N, V y M, y se recorren todas. Lo que se perdía era la curva: `stations` solo tenía las secciones comunes, a L/4, y la cuerda entre dos deja fuera hasta `w (L/4)²/8`.

Con `load_envelopes[].stations = n` la curva tiene los `n` puntos `k/(n − 1)`. En `linearStatic` se recupera cada caso en esos puntos desde sus desplazamientos y cada combinación es la suma `Σ γ F`, también con asientos y temperatura. No se guardan en los casos: con cien combinaciones ocuparían más que todo el resto. En los demás métodos los puntos se piden antes de resolver y salen también en las `stations` de cada caso. Si un caso no los tiene, falla en vez de callar.

Una carga puntual hace saltar los diagramas, y entre dos puntos repartidos la recta quedaba corta a un lado: 60 kN en x/L = 0,37 daban 60 en 0,3 y 0 en 0,4. Cada carga puntual de cualquier caso añade dos puntos a su barra, `p` y el `f64` siguiente, que son las secciones que ya usa cada caso para el valor de antes y el de después. Las de una carga móvil no están en los casos y no se añaden.

Coste en un pórtico de 343 nudos, 798 barras, 8 casos y 40 combinaciones en `linearStatic`, compilado con optimización y con la máquina ocupada (menor tiempo de CPU de tres):

| Envolvente | CPU | Memoria | Salida |
| --- | --- | --- | --- |
| Ninguna | 7,6 s | 1979 MB | 87 MB |
| Secciones comunes | 8,6 s | 2123 MB | 98 MB |
| 21 puntos | 9,5 s | 2310 MB | 115 MB |
| 33 puntos | 10,4 s | 2446 MB | 130 MB |

**Espectro.** En una barra sin cargas dinámicas cada modo da un momento lineal, así que el cuadrado de su combinación es una parábola y el momento total es `M(x) ± √(a x² + b x + c)`. Su máximo no está donde el de `M`. Se busca con la parábola que pasa por la mayor de las secciones y sus dos vecinas, se añade ese punto y se lee todo otra vez. Solo se hace con el campo, porque añade secciones a los resultados.

| Qué | Contra qué | Diferencia |
| --- | --- | --- |
| Viga de pórtico con carga uniforme, puntual y trapezoidal y viento, 5 combinaciones y un caso, 33 puntos | Estática desde el extremo de la viga | Menos de 10⁻⁹ |
| Los picos de la misma | Recorrido de 20 001 puntos de esas fórmulas | Ninguno lo pasa; menos de 10⁻⁷ en M |
| Viga cargada con sismo horizontal, dos sentidos | Máximo de `M ± √(…)` en 100 001 puntos | Menos de 10⁻⁶ |
| P-Delta y sus combinaciones, espectro, etapas en primer y segundo orden, historia, armónico, cargas móviles, losa sobre el terreno, pushover y no lineal | Los 7 puntos pedidos, sin que falte ninguno | — |

## 4. Cargas, espectro y apoyos que se mueven en un documento

`cases[].prescribed` ya entraba en `static_loads` del espectro. Quedaban fuera las combinaciones sin sismo: `responseSpectrum` rechazaba las del documento. Con `spectrum_factor: 0` se podían escribir como sísmicas, pero sus filas salían como extremos, sin el cortante que acompaña al momento. Ahora se resuelven con la misma factorización, en las mismas secciones, y salen en `combinations` como en `linearStatic`.

`crates/engine-api/tests/one_document.rs`: pórtico de dos vanos con cuatro combinaciones de cargas, una con un asiento, y dos con sismo, una de ellas con el asiento. La envolvente única es, en 13 puntos y en los picos, el mayor de las de dos documentos, uno `linearStatic` y otro con el espectro solo: 10⁻⁵ N o N·m. Un muro de `concrete_design` da lo mismo que en `linearStatic` con esa combinación.

## 5. Límites

- La curva entre dos puntos puede perder `w s²/8`, con `s = L/(n − 1)`. Los picos están en `extremes`.
- En el tiempo el máximo se busca en las secciones leídas: hasta L/16 en barras cargadas, o las de `stations`.
- Una envolvente no está en equilibrio: hay que diseñar con sus filas.
- Con espectro no se sabe qué cortante acompaña al mayor momento.
- `modal`, `buckling.linear`, `randomVibration` y `footfall` no dan fuerzas que actúen juntas, y la rechazan.
