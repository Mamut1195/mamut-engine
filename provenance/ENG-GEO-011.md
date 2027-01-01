# Bitácora de sala limpia · ENG-GEO-011

- Ticket / PR: MAM-1055, zapatas combinadas y zapatas con viga de enlace. Sin PR.
- Autor: Amp, subagente · 2026-12-24 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: `Combined` y `Strap`, ahora `Straps`, en `engine_geo::footing` (`footing/combined.rs` y `footing/strap.rs`).
- Fuentes permitidas usadas: ninguna externa. La estática de vigas y la hipótesis clásica de la viga de enlace, con la resultante de cada zapata en su centro, son conocimiento general, no verificado en una fuente. No se abrió ninguna norma.
- Derivaciones propias: las de este documento. La presión de contacto es la de ENG-GEO-007.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-geo/tests/combined.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Problema

Una zapata rígida rectangular recibe varias columnas y una carga uniforme `w`, el peso menos el agua. Hay que dar el cortante y el momento de cualquier sección completa normal a un lado, y sus valores más desfavorables. Además, dos zapatas unidas por una viga rígida, sin peso y sin suelo debajo, una de ellas con la columna fuera de su centro.

## 2. Signos

`s` avanza a lo largo del lado o de la viga. El cortante `V` es la fuerza hacia arriba sobre la parte anterior a la sección. El momento `M` es positivo si estira la cara inferior, la del suelo. Así `dM/ds = V`. En el centro de una columna, `V` baja `n` y `M` sube `m`, el momento de la columna que aprieta la parte siguiente: con el lado según `t`, `m = my·t_x − mx·t_y`.

## 3. Zapata combinada

La carga total, columnas más `w·A` en el centro, va a `Plan::contact`. Como la presión equilibra justo esa carga, `V` y `M` son cero en los dos extremos. En una sección,

`V = G(s) − w·A(s) − Σ nᵢ`, `M = G₁(s) − w·A₁(s) − Σ [nᵢ(s − sᵢ) − mᵢ]`,

con las columnas de centro anterior a `s`. `G`, `G₁`, `A` y `A₁` son la fuerza y el momento respecto de la sección de la presión y del área de la parte anterior, dados por `Plan::cut`.

**Columnas.** Los máximos se buscan fuera de las columnas, con sus caras incluidas. En una cara el equilibrio da lo mismo sea cual sea el reparto de la carga dentro de la columna, así que no se supone ninguno. El momento bajo el eje puede ser mayor que en las caras. No contarlo es correcto con una columna unida a la zapata, que ahí tiene mucho más canto, y queda del lado inseguro con una placa flexible o mampostería. Para esos casos se da un tamaño menor, o cero, que toma el momento en el eje y queda del lado seguro. Las columnas cuyas proyecciones se solapan cuentan como una.

**Extremos exactos.** Entre los vértices del plano y los puntos donde el borde del contacto cruza sus lados, los límites de cada franja son rectas y la presión es lineal. La carga por metro es entonces un polinomio de grado 2 en `s`, y `V` uno de grado 3. Cuatro valores de `V` lo determinan, y las raíces de su derivada separan los tramos donde `V` solo sube o solo baja. En cada tramo hay a lo sumo un cero de `V`, que se halla por bisección sobre el propio `V`. El mayor momento está en una cara o en uno de esos ceros; el mayor cortante, en un extremo del intervalo o en una de esas raíces. No hay malla que pueda saltarse un máximo.

**Cortante a una distancia `d`.** Se busca en todas las secciones a `d` o más de las caras. Entre dos columnas separadas menos de `2d` no hay ninguna: se toman las que están entre los dos puntos a `d` de cada cara, sin salir del hueco. Es continuo al variar `d` y queda del lado seguro.

## 4. Viga de enlace

La viga va del centro de la primera zapata al de la segunda, a distancia `L`. A lo largo de ella la resultante de cada zapata está en su centro. Con las columnas en `sᵢ` y sus momentos `mᵢ`,

`R₂ = (n₁s₁ + m₁ + n₂s₂ + m₂)/L`, `R₁ = n₁ + n₂ − R₂`.

En la dirección transversal cada zapata toma el momento de su propia columna, `n·(distancia a la viga)` más el momento aplicado, con presión lineal y despegue si hace falta. La viga no tiene torsión. Es un reparto en equilibrio, no la solución de rigideces. La presión sale de `Plan::contact` con `Rᵢ + wᵢAᵢ`. Si esa fuerza no es positiva, la zapata se levanta y el resultado lo dice, con la fuerza que falta. El cortante y el momento usan la misma viga de la sección 3, con las dos zapatas.

Se rechazan los planos que no son rectángulos, las columnas fuera de su zapata y las zapatas que no dejan viga libre entre ellas, medido a lo largo de la viga. Por esto último se rechazan también dos zapatas muy oblicuas a la viga cuyas proyecciones se solapan aunque no se toquen.

## 5. Precisión de `Plan::cut`

`Plan::cut` mide desde la recta de presión nula. Si la pendiente de la presión es solo redondeo, esa recta queda a unos 10¹⁶ m y se pierden todas las cifras. Una zapata de 2 m × 3 m girada 0,7 rad, con 600 kN centrados, da en su mitad 400 089 N y un momento del orden de 10¹⁸ N·m, en vez de 300 000 N y 150 000 N·m. Sin girar y con 1 nm de excentricidad, el momento sale −362 583 N·m.

Aquí se evita sin tocar esa función: con contacto completo, la menor presión se separa como carga uniforme y `Plan::cut` recibe solo el resto, cuya recta nula pasa por un vértice. `Plan::cut` queda como estaba, así que quien la llame directamente conserva el problema.

## 6. Comprobaciones

- Dos columnas de 600 y 900 kN con contacto completo, a mano: −120 kN·m a 2,4 m, entre las columnas, y 250,9 kN·m en la última cara. El peso no cambia nada.
- Columnas de tamaño cero: el momento en el eje.
- Cortante con `d` menor que medio hueco, mayor que medio hueco y mayor que el hueco. Voladizo más corto que `d`.
- Plano girado y fuera del origen, con momentos en las dos direcciones, contra la presión lineal integrada a mano, y los saltos `−n` y `m`.
- Contacto parcial con triángulo de presión, a mano.
- Una columna con despegue en dos direcciones: lo mismo que `Plan::cut` en las caras, como lo usa hoy el motor.
- Tres columnas y cinco casos, con despegue, una columna que tira y peso dominante: los extremos contra 4001 secciones, y el cortante y el momento contra una integral numérica de la presión.
- Presión casi uniforme, con excentricidades de 0 a 10 µm.
- Viga de enlace a mano en cuatro direcciones, con momentos, y oblicua a las dos zapatas. Levantamiento a los dos lados del límite, con y sin peso, y vuelco transversal.
- Cortante y momento nulos en los dos extremos en todos los casos anteriores que los miran. Todos los errores.

## 7. Límites

- Solo plantas rectangulares: no hay zapata combinada trapecial.
- Las fuerzas son totales de todo el ancho. No dicen cómo se concentra el momento cerca de cada columna: en la dirección corta de una zapata larga, promediar en todo el largo es inseguro y hay que repartir en bandas. Tampoco se da la torsión de la sección.
- Zapata rígida: con un suelo rígido y una zapata delgada, la presión se concentra bajo las columnas.
- La viga de enlace es equilibrio puro. No comprueba su rigidez, ni que las presiones de las dos zapatas se parezcan, ni su asiento.
- Una columna de esquina pide dos vigas de enlace: está en [ENG-GEO-031](ENG-GEO-031.md), con el peso de la viga.
- Sobre las zapatas, el diagrama de la viga supone que la zapata la empuja donde el suelo empuja a la zapata.
