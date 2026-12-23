# Bitácora de sala limpia · ENG-LOAD-005

- Ticket / PR: MAM-1055, cargas por área y presión con la profundidad. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-23 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: `engine-input/1` gana `cases[].pressure_loads` y `cases[].area_loads`, los dos opcionales. `element/1` gana `MemberLoad::Pressure`. El catálogo de unidades gana `unit_weight`. `results/1` no cambia.
- Fuentes permitidas usadas: el código y las bitácoras de este repositorio. No se abrió ningún libro, artículo ni página externa para este cálculo.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-loads/tests/area.rs`, `crates/engine-elements-shell/tests/invariants.rs` y `crates/engine-api/tests/area_loads.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Presión con la profundidad

`p(Z) = p₀ + γ (nivel − Z)` donde `Z ≤ nivel`, y cero por encima. Actúa según el +z local de la lámina. El elemento la integra con sus funciones de forma: `f_i = ∫ N_i p dA`.

La superficie libre puede cortar el elemento, y ahí `p` tiene un quiebro que una cuadratura normal no ve. La altura es bilineal en `(r, s)`. Para cada `r`, el tramo mojado termina en el `s` donde la altura iguala el nivel. Se integra con dos puntos de Gauss en ese tramo, donde el integrando es cúbico, y con tres en `r`, partido donde el nivel corta los lados inferior y superior. En un paralelogramo el integrando en `r` es de grado cuatro, así que la integral es exacta. En otro cuadrilátero cortado por el nivel queda un error pequeño: menos de 0,1 % en el trapecio de la prueba. Sin corte bastan los cuatro puntos habituales.

Un factor de combinación multiplica `p₀` y `γ`, nunca el nivel.

## 2. Carga por área sobre un paño sin láminas

El paño es un polígono plano y convexo. `engine_loads::area` da el ancho que carga cada borde y no conoce barras.

En una dirección, cada franja paralela a la luz es una viga simple entre los dos bordes que cruza: la mitad de su carga va a cada uno. Una franja uniforme tiene su resultante en el centro, igual que esas dos mitades, así que se conservan la fuerza y el momento en cualquier paño convexo. Con cuerda `c(t)` a través de la luz, el ancho por longitud de borde es `c/2 · |dt/ds|`, lineal entre vértices. Un borde paralelo a la luz no recibe nada.

En dos direcciones, cada punto carga el borde más cercano. En un rectángulo salen triángulos en los lados cortos y trapecios en los largos, y la simetría conserva la resultante. En otra forma el momento no se conservaría, y por eso se rechaza y se pide la luz.

## 3. De los bordes a la estructura

`engine-api` sigue cada borde de nudo en nudo:

- una barra recibe una carga uniforme o trapezoidal en la parte que le toca;
- en un brazo rígido, la carga va a su nudo con el momento `d × F`, porque las cargas de barra se refieren a la parte deformable;
- donde no hay barra, el lado de una lámina recibe `∫ N q ds` en sus dos nudos;
- donde no hay nada, es un error que nombra el borde.

El resultado son cargas de barra y de nudo normales. Combinaciones, masa, P-Delta, pisos y diagramas no saben que venían de un área.

## 4. Límites

- El reparto supone que el paño apoya en sus bordes. No da la flexión del propio paño ni su rigidez en el plano; para eso está la lámina.
- Un brazo rígido fuera de la línea del borde lleva la carga a la barra sin el momento de esa excentricidad.
- `masses_from_case` rechaza un caso con `area_loads`, porque solo leería la parte de los nudos. `system_case` la cuenta entera.
- La reducción de la carga viva y sus patrones no están aquí: la primera es de cada norma, y los segundos se escriben con casos.
- No hay coeficientes de viento, nieve ni empuje: el usuario da la presión.

## 5. Comprobaciones

- Fuerza y centro de los bordes frente al área y el centroide por triángulos, en cinco paños sobre un plano oblicuo, con cuatro luces y los dos sentidos de giro.
- Fuerza y altura del empuje frente a la suma de 20 000 franjas horizontales, en tres formas, cuatro numeraciones y cinco niveles.
- Piso con vigas partidas, una al revés, brazos rígidos y un muro en lugar de la cuarta viga: las seis reacciones iguales a la carga total en su centro.
- Momento de las vigas de un piso en dos direcciones: `q (3L² − 4a²)/24`.
- Pared de depósito con el nivel dentro de un elemento: reacción `γ h²/2` a la altura `h/3`.
- Edificio de 40 pisos con carga de piso y viento: la base recibe el total con un error de 1e-12.
