# Bitácora de sala limpia · ENG-GEO-013

- Ticket / PR: MAM-1055, muelles de la base e interacción de asientos con la estructura. Sin PR.
- Autor: Amp, subagente · 2026-12-24 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: módulo `base_springs` de `engine-geo`; `Ground::flexibility` y `Compressibility::tangent` en `settlement`; `Ground::under_footings` y `Ground::settlement_at` más rápidos con los mismos bits.
- Fuentes permitidas usadas:
  - NIST GCR 12-917-21 (2012), *Soil-Structure Interaction for Building Structures*, dominio público. <https://www.nehrp.gov/pdf/nistgcr12-917-21.pdf> y su revisión 1, <http://nehrp-consultants.org/publications/download/nistgcr12-917-21REV1.pdf>. Tablas 2-2a y 2-2b, páginas 2-11 y 2-12, vistas como imagen: las expresiones de Pais y Kausel que usa el módulo, las de Gazetas y la figura de los ejes.
  - FEMA P-2091 (2020), *A Practical Guide to Soil-Structure Interaction*, dominio público. <https://www.fema.gov/sites/default/files/documents/fema_p-2091-soil-structure-interaction.pdf>. Páginas 6-4 a 6-11: segunda impresión de `Kz`, `Kyy`, `Kx`, `ηz`, `ηyy` y `ηx`, que coinciden con NIST.
  - G. Gazetas (1983), *Analysis of machine foundation vibrations: state of the art*. <http://ssi.civil.ntua.gr/downloads/journals/1983-SDEE_Foundation%20Vibrations%20STATE%20of%20the%20ART.pdf>. Página 15, radios de los discos equivalentes; página 16, tabla 2 con las soluciones numéricas de Domínguez y otros autores.
  - G. Gazetas (1991), *Formulas and charts for impedances of surface and embedded foundations*. <http://ssi.civil.ntua.gr/downloads/journals/1991-ASCE_FORMULAS%20AND%20CHARTS%20FOR%20IMPEDANCES%20OF%20SURFACE%20AND%20EMBEDDED%20FOUNDATIONS.pdf>. Páginas 1364 a 1368: tablas 1 y 2, ejes y punto de referencia.
- No verificado en su origen: Pais y Kausel (1988), *Approximate formulas for dynamic stiffnesses of rigid foundations*, es de pago. Solo se leyó su resumen, y las expresiones a través de NIST y FEMA.
- Conocimiento general, sin fuente abierta: las rigideces exactas del disco rígido y la fórmula de Sherman y Morrison de una prueba.
- Derivaciones propias: las de las secciones 3 y 4.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica y contra tablas publicadas, en `crates/engine-geo/tests/base_springs.rs` y `crates/engine-geo/tests/settlement.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Problema

Los apoyos de la estructura no se mueven con el terreno. Hay dos maneras de devolverle ese movimiento: un muelle por zapata, o los asientos de todas las zapatas impuestos en los apoyos y repetidos hasta que cuadren con las reacciones. La segunda necesita saber cómo cambia cada asiento con cada fuerza, y muchos cálculos de asientos.

## 2. Muelles de la base

`B` es medio lado corto, `L` medio lado largo y `D` la profundidad de la base. Las expresiones están en la documentación del módulo.

**Ejes.** NIST pone `x` a lo largo del lado largo. `Kxx` es el giro alrededor de `x`: el brazo es el lado corto y es la rigidez pequeña. El módulo recibe los lados según `x` e `y` en cualquier orden y asigna cada rigidez a su eje. Lo confirman la figura de NIST, el texto de Gazetas (1991), página 1365, y los números de Gazetas (1983). El punto de referencia es el centro de la base: Gazetas (1991), página 1366, lo dice de sus expresiones y de casi toda la literatura. NIST no lo dice.

**Erratas y ambigüedades encontradas.**

- NIST, tabla 2-2b, columna de Gazetas, giro alrededor de `y`. Imprime `1 + 0.92 (d/B)^0.6 [1.5 + (d/D)^1.9 (B/L)^−0.6]`. El original es `1 + 0.92 (d/L)^0.6 [1.5 + (d/L)^1.9 (d/D)^−0.6]`. Con `L/B = 4` y `D = B` la versión impresa da una rigidez 2,8 veces mayor. La revisión 1 la conserva. El módulo no usa esa columna.
- NIST llama `K_emb,rx` al acoplamiento `(D/3) K_emb,x`. Une el desplazamiento según `x` con el giro alrededor de `y`; Gazetas (1991) lo escribe `K_x−ry`.
- FEMA P-2091, página 6-4, dice que `z` va hacia abajo y su figura 6-2 lo dibuja hacia arriba. No cambia las rigideces.
- En la columna de Pais y Kausel no se encontró ninguna errata: NIST y FEMA coinciden en lo que imprimen las dos, y las seis rigideces en superficie cuadran con las soluciones numéricas.

**Precisión en superficie**, con ν = 0,3:

| Rigidez sobre el disco equivalente | vertical | lado largo | lado corto | giro sobre el largo | giro sobre el corto | torsión |
|---|---|---|---|---|---|---|
| `L/B = 1` | 1,041 | 1,019 | 1,019 | 1,009 | 1,009 | 1,048 |
| `L/B = 2` | 1,067 | 1,024 | 1,086 | 1,079 | 1,058 | 1,029 |
| `L/B = 4` | 1,149 | 1,060 | 1,193 | 1,212 | 1,161 | 1,173 |

Frente a las soluciones de Domínguez, la mayor diferencia es del 10,3 %, en la torsión del cuadrado. Allí otra solución de la misma tabla queda a un 1,4 %. El resto queda por debajo del 9 %.

**Con profundidad**, los factores, salvo el de torsión, difieren menos de un 15 % de los de Gazetas (1991) hasta `D = B` con `L/B` de 1 y 2, y hasta `D = B/2` con `L/B = 4`. Fuera de eso se separan más: la rigidez de giro sobre el lado corto difiere un 47 % con `L/B = 4` y `D = 2B`. La de torsión va de un 28 % menos a un 42 % más que la de 1991 entre `D = B/2` y `D = 2B`: es la menos segura.

**Acoplamiento.** Con profundidad, una fuerza horizontal también gira la zapata. Seis muelles separados no lo recogen. El giro bajo un momento sale corto en `K_h (D/3)² / K_giro`: hasta un 2 % con `D = B/2`, 7 % con `D = B` y 15 % con `D = 2B`, para `L/B` de 1 a 4.

## 3. Matriz de flexibilidad

El asiento en el centro `i` es

`w_i = Σ_j P_j/A_j · e_ij + Σ_z ε(σ'0(z), Σ_j P_j/A_j · I_ij(z)) h`

con `e_ij` el asiento elástico por presión unidad e `I_ij(z)` el incremento de tensión por presión unidad. Su derivada es

`F_ij = ∂w_i/∂P_j = 1/A_j · [e_ij + Σ_z ε'(z) I_ij(z) h]`

con `ε' = mv`, o `C / ((1 + e0) ln 10 σ'f)`, con `Cr` por debajo de σ'p y `Cc` desde σ'p. Es la derivada exacta de la suma que calcula `settlement_at`, con los mismos subestratos. En σ'p la pendiente salta y se toma la de más carga: así, un suelo normalmente consolidado y sin carga usa `Cc`.

`F` incluye la diagonal, el efecto de cada zapata sobre sí misma. No es simétrica: mide el asiento de un punto bajo la carga de un área, y la pendiente es la del suelo bajo ese punto.

Si la estructura responde con `R(w)`, de rigidez `K = −∂R/∂w`, el paso de Newton sobre `R(w(P)) − P = 0` es `(I + K F) ΔP = R(w(P)) − P`.

## 4. Rapidez

**Dónde se iba el tiempo.** 400 zapatas y 171 profundidades son 27 millones de rectángulos y 109 millones de esquinas. Un núcleo de esquina aislado cuesta 19 ns, y 15 ns son del `atan2`. Los logaritmos de la deformación y la tensión efectiva inicial se calculan una vez por punto y profundidad, no por pareja: pesan poco.

**Qué se repite.** El efecto de una zapata en un punto solo depende de los lados de su rectángulo medidos desde el punto. Se numeran los rectángulos distintos y cada uno se calcula una vez por profundidad. Las esquinas también se comparten: los núcleos son impares en cada lado y simétricos entre los dos, bit a bit. La parte que depende de un solo lado se calcula una vez por lado, y el desplazamiento del fondo de un estrato vale como el del techo del siguiente, aunque cambie ν. La tensión inicial se pide una vez por profundidad.

**Por qué no cambia ningún bit.** Dos rectángulos son iguales solo si sus lados tienen los mismos bits. Las sumas conservan el orden de las zapatas y de las profundidades.

**Regla gruesa del error.** No repite evaluaciones: con `n` par, los puntos medios de `n/2` subestratos caen en los bordes de los `n` finos. Cuesta un tercio del total y no se puede quitar sin cambiar el error publicado.

**Memoria.** Las parejas se tratan en bloques de 2¹⁸ si las zapatas están alineadas en los dos ejes, y de 2¹² si no, para no salir de la caché.

**Opción que cambia los últimos bits, no aplicada.** La suma de los cuatro ángulos de un rectángulo es el ángulo del producto de cuatro números complejos, con un solo `atan2`. En un ensayo aislado de 1024 rectángulos y 50 profundidades baja de 82 a 28 ns por rectángulo, 3 veces menos, con una diferencia máxima de 1,4e-16 de la presión y de 7e-15 en la suma relativa de todas. Muy lejos de la zapata, un redondeo puede dejar el ángulo negativo y sumarle 2π por error: habría que tratarlo antes de usarla.

## 5. Comprobaciones

- Muelles: rectángulo de relación 4 a mano; cuadrado contra el disco exacto al 5 %; relaciones 1, 2 y 4 contra la tabla de 1983 al 11 %; factores de profundidad contra las expresiones de 1991 al 15 %; lados cambiados, igualdad exacta; profundidad cero; escala; todos los errores.
- Asientos: 72 zapatas de dos tamaños, en malla regular y desplazadas, contra la regla escrita en la prueba con `Footing::stress_at`, `Footing::displacement_at` y `Compressibility::strain`. Coinciden los bits de cada estrato.
- Fuera del commit, la misma huella de todos los bits antes y después en seis casos de hasta 400 zapatas y tres estratos, uno sobreconsolidado que cruza σ'p.
- Flexibilidad: contra diferencias finitas centradas de `settlement_at` a 1e-6, con tres zapatas y con 72; en terreno elástico, `F P` es el asiento a 1e-12.
- Viga continua de dos vanos sobre tres zapatas, con su rigidez a mano: el mayor desajuste de las reacciones baja de 1,09 MN a 5,6 kN, 0,27 N y 1e-9 N en tres pasos. Repetir sin la matriz divergiría.

## 6. Límites

- Los muelles son de un semiespacio homogéneo y de una zapata sola, sin despegue, deslizamiento ni plastificación. El módulo `G` lo da quien llama, ya reducido por la deformación. La rigidez con la frecuencia está en [ENG-GEO-029](ENG-GEO-029.md).
- Las fuentes leídas no dan rango de validez en `L/B` ni en `D/B` para Pais y Kausel. El módulo no pone ninguno.
- El muelle vertical y la flexibilidad cuentan los dos el asiento propio de la zapata: no se suman.
- La flexibilidad usa el asiento del centro de una zapata flexible, como `settlement_at`, y presión uniforme. No da giros.
- Una presión negativa sobre un estrato que consolida sigue siendo un error, también durante las iteraciones.
- Con varios datos malos a la vez, el error que se nombra puede ser el de otra zapata u otra profundidad que antes.
