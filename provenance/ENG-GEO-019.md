# Bitácora de sala limpia · ENG-GEO-019

- Ticket / PR: MAM-1055, zapatas combinadas y vigas de enlace unidas al análisis. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-25 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: `more_nodes` y `straps` de `foundations`, y `more_columns` y `straps` de `concrete_design` en `engine-input/1`; `concrete_straps`, `node` y `at` en `results/1`; `largest_in_wide_box` en `engine_geo::footing`.
- Fuentes permitidas usadas: ninguna externa nueva. La viga de la fila y la de enlace son las de ENG-GEO-011; el suelo y el hormigón, los de ENG-GEO-010; la búsqueda, la de ENG-GEO-015.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-api/tests/combined_footings.rs` y `crates/engine-geo/tests/extremes.rs`, y con los vértices uno a uno (sección 5).
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Suelo

Una zapata con `more_nodes` es un solo bloque rígido. Cada columna da su reacción en su nudo, con `±t H` en los momentos por el canto. La suma respecto al primer nudo, con el peso y el agua en el centro, entra en `Plan::contact`. En el vuelco, cada columna es una acción aparte.

Con `straps`, la viga centra la fuerza del suelo bajo cada zapata a lo largo de la viga (ENG-GEO-011). En la otra dirección, cada zapata toma el momento de su columna. La viga es rígida y sin suelo debajo; su peso y las zapatas con dos vigas están en [ENG-GEO-031](ENG-GEO-031.md). El deslizamiento usa la fuerza horizontal de la propia zapata: la viga no la reparte.

## 2. Hormigón a lo largo de la fila

Las columnas van en fila según un lado de la zapata. A lo largo de ella se calcula como viga, con `Combined`: los mayores momentos en cada cara y el mayor cortante a `shear_distances` de las columnas, repartidos en el ancho. Con varias filas trabaja como losa, y el motor da error.

## 3. Hormigón a través de la fila

La presión del suelo no dice qué columna sostiene cada parte. A cada una se le asigna la línea de presión que la equilibra a ella sola: lineal, con su carga y su momento transversal, y de cualquier signo. Con toda la base en contacto, la suma de esas líneas es la presión de la zapata. Si parte se despega, la presión deja de ser esa suma. La diferencia no tiene fuerza ni momento propios, porque ambas equilibran las mismas cargas, y se reparte según el tamaño de cada carga vertical.

El momento y el cortante de cada columna van a las barras de su ancho, `bands`, cortado a media distancia de la columna vecina. Es el reparto usual de vigas transversales bajo cada columna. `bands` es obligatorio porque su valor es de cada norma.

En el punzonamiento, cada columna se equilibra con la presión de dentro de su propio perímetro. Un perímetro que alcanza otra columna da error, porque ahí manda el cortante de todo el ancho. Con viga de enlace también lo da: la viga cruza el perímetro y lleva parte de la carga.

## 4. Espectro

Con `n` columnas hay `5n` fuerzas y `2^(5n)` combinaciones de sus extremos: 1024 con dos, un millón con cuatro. `largest_in_wide_box` busca el peor estado de cada comprobación:

1. Halla las menores presiones de las esquinas. Son lineales mientras toda la base toca, así que basta ir de cada variable a su mejor extremo, y es exacto. Si ninguna se anula, no hay despegue en ningún estado.
2. Sin despegue, las comprobaciones lineales, o cocientes de lineales con divisor positivo, se hallan igual, también exactas.
3. Con despegue, o si la comprobación no es de esas, parte del centro, de los dos extremos de todos los rangos y de los peores estados de las comprobaciones anteriores. De cada uno pasa de vértice en vértice hasta que ninguno mejora, y desde los cuatro mejores sube por el interior como ENG-GEO-015.

Es una búsqueda local, no una cota.

## 5. Comprobaciones

- Dos columnas de 600 y 900 kN sobre 6 m × 2 m: presión, momento arriba entre ellas y abajo en la última cara, cortante y momento transversal, a mano, en SI y kN-m, y con la zapata girada en planta. Error menor que 1e-7.
- Momento transversal en una sola columna, con toda la base en contacto y con despegue, a mano.
- Punzonamiento de cada columna con su presión interior, a mano.
- Tensión del acero en servicio con la sección fisurada resuelta en la prueba, y tracción de las bielas, `V cot θ`.
- Viga de enlace: reacciones, momento mayor y cortante a mano; sin ella, la misma zapata se despega. Una columna que tira hacia arriba pasa a `unstable` al peso exacto que da la estática.
- Espectro con toda la base en contacto: presión y momentos contra la suma de los extremos.
- Espectro contra los 1024 vértices calculados uno a uno como casos estáticos, en 12 zapatas de dos columnas y 12 pares con viga (prueba temporal, sin guardar). Las cargas son distintas en cada una y las aceleraciones, de 0,4, 1,5 y 3 m/s². Presión, contacto, vuelco, deslizamiento con adherencia, flotación, capacidad con dos métodos, momentos, cortantes, punzonamiento y uso de la viga: ningún vértice superó a la búsqueda en más de 1e-6. Antes de partir de todos los estados, el deslizamiento quedaba hasta un 0,5 % corto.

- Tiempo en release, con el orb compartido: con despegue y comprobaciones de suelo y hormigón, unos 0,05 s por zapata de dos columnas y 0,3 s con cinco; con toda la base en contacto, unos 0,01 s con dos o tres.

## 6. Límites

- Una fila de columnas y zapata rectangular rígida. Lo demás, con láminas sobre resortes.
- Todas las columnas de una zapata están al mismo nivel.
- Cada zapata admite hasta dos vigas de enlace que no estén en línea, con una sola columna en cada zapata.
- La viga de enlace no lleva suelo ni torsión.
- Con espectro y despegue, la búsqueda puede perder un pico estrecho.
