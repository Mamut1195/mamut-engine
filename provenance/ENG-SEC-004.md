# Bitácora de sala limpia · ENG-SEC-004

- Ticket / PR: MAM-1055, secciones de hormigón armado: resistencia, servicio, cortante y torsión. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-23 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: ninguno del análisis. Paquete `engine-design`, módulos `section` y `shear`, que solo depende de `engine-core`. El método `concreteSections` de `engine-api` lo lleva a JSON y TOML.
- Fuentes permitidas usadas: `docs/AXES_CONVENTION.md`, y para comprobar, MIT OpenCourseWare 1.054, primavera de 2004, «Design Example 3: Analysis of Columns Subject to Biaxial Bending», <https://ocw.mit.edu/courses/1-054-mechanics-and-design-of-concrete-structures-spring-2004/0b7329ec8d7726fb6200b82a1e407750_design_example_3.pdf>. No se abrió ninguna norma.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica y ejemplo publicado, en `crates/engine-design/tests/section.rs`, `tests/shear.rs`, `crates/engine-api/tests/concrete_sections.rs` y `bindings/python/tests/test_parts.py`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Qué recibe y qué no sabe

El paquete no nombra normas ni propone valores. Recibe el contorno, las barras, la curva de cada material, las deformaciones límite, un factor según la deformación de la barra más traccionada y un tope de compresión. Una norma que reduce la sección da el factor y el tope; una que reduce cada material da curvas ya reducidas. Una prueba usa dos normas inventadas, una de cada tipo.

## 2. Integral del hormigón

`ε = ε0 + κy z − κz y`. Con `u` hacia la cara más comprimida y `v` perpendicular, `ε` solo depende de `u`. El teorema de Green convierte las integrales de superficie en integrales por los lados:

`∫σ dA = −∮ σ v du`, `∫σ u dA = −∮ σ u v du`, `∫σ v dA = −∮ σ v²/2 du`, en sentido antihorario; los huecos van en sentido horario.

Cada lado se parte donde la curva cambia de fórmula. En cada parte `v` es lineal en `u` y la tensión es un polinomio de grado 2 o menor, así que el integrando tiene grado 4 o menor y tres puntos de Gauss lo integran sin error. No hay fibras ni malla. Si la parábola tiene otro exponente se usan ocho puntos con `1 − ε/ε_c = w²`, que quita el extremo no suave; frente a la solución cerrada con exponente 1,4 la diferencia es menor que 1e-9.

A cada barra se le resta la tensión del hormigón cuyo sitio ocupa. Con bloque de tensiones, el borde del bloque descuenta la barra poco a poco, como un círculo que lo cruza: `(θ − sen θ cos θ)/π` de su área. Antes aparecía de golpe y dejaba un salto de hasta un 0,5 %.

Una zona con otro hormigón, como un núcleo confinado, suma sus lados con su curva y resta los mismos lados con la curva del contorno. Cada barra lleva su acero y descuenta el hormigón de su zona. Una zona no puede salirse del contorno, tapar un hueco ni solaparse con otra.

## 3. Planos límite

Para cada dirección de compresión, los planos en que se agota la sección forman un camino de un parámetro: la barra más lejana en su límite, la cara comprimida en el suyo y, por último, el giro alrededor de la profundidad que tiene la deformación uniforme en los dos planos extremos. Sin límite para el acero, el camino empieza en curvatura infinita y se recorre con la profundidad del eje neutro.

## 4. Búsqueda

`strength_along` busca el plano cuyas fuerzas son proporcionales a la demanda. `moment_strength` fija el axil y la dirección del momento. En los dos casos hay dos incógnitas, el ángulo y el parámetro del camino, resueltas una dentro de otra con secantes y bisección.

Los momentos se miden desde la recta que une el origen con la compresión pura (o la tracción pura). Es un cambio lineal, conserva los rayos y evita la indeterminación de un axil centrado en una sección sin simetría.

El factor multiplica las tres fuerzas, así que no cambia el rayo: con la demanda proporcional se aplica al final. El tope corta después.

### Dos ramas en secciones muy asimétricas

En una L esbelta cerca de la compresión pura, la recta de la demanda puede cortar dos veces el camino de un mismo ángulo. La búsqueda interior pasaba de una rama a otra y la exterior tomaba ese salto por una raíz: el error llegó al 18 % en 38 880 casos de prueba. Ahora un salto no cuenta como respuesta. Se buscan las dos incógnitas a la vez con Newton, desde las celdas de una rejilla de 90 × 60. Con el cambio, los mismos 38 880 casos difieren como mucho en 8e-11 entre los dos caminos.

## 5. Estado de servicio

`service_state` busca `ε0`, `κy` y `κz` que equilibran las tres fuerzas, con el hormigón sin tracción. Las fuerzas derivan de una energía convexa en las deformaciones, así que Newton con la rigidez de la sección fisurada y un paso acortado llega siempre al mismo estado. La integral es la del apartado 2 con la tangente en lugar de la tensión.

El ancho de fisura es `s (ε − ε_ts)`: la separación `s` y la deformación media `ε_ts` que quita el hormigón entre fisuras las da quien llama. Se da junto a la barra más traccionada y en la cara de ese lado. La rigidez secante es el momento entre la curvatura en su dirección.

## 6. Cortante y torsión

Celosía con bielas de cotangente `c` y brazo `z`. Una fisura mide `z c` a lo largo de la barra y la cruzan `z c / s` estribos:

- Estribos: `A f z c / s`. Bielas: `σ b z c / (1 + c²)`. Total: hormigón más estribos, sin pasar de las bielas.
- Tubo de pared `t`, con área `A₀` y perímetro `p` de la línea media. El flujo es `q = T / (2 A₀)`. Una rama de estribo da `T = 2 A₀ (A₁ f / s) c`; las barras, `2 A₀ A_l f / (p c)`; las bielas, `2 A₀ t σ c / (1 + c²)`; la fisuración, `2 A₀ t σ_t`.
- Juntos: el estribo exterior suma `(V − V_c) / (z c n)` y `q / c`. Las bielas suman sus dos cocientes, como en una sección hueca. La tracción longitudinal es `(V − V_c) c + q p c`.

El ángulo, la tensión de las bielas y `V_c` cambian con cada norma y los da quien llama. La línea media sale de meter cada lado del contorno `t/2` hacia dentro. Los huecos no cuentan.

## 7. Comprobaciones

- Ejemplo del MIT, columna cuadrada con 12 barras: compresión pura a 1e-4, punto equilibrado a 0,8 %, flexión pura a 0,1 %. El ejemplo toma 60 ksi a una deformación de 0,002 con un módulo de 29 000 ksi, que no concuerdan del todo.
- El mismo ejemplo a 45°: publica 11 074 kip·in, con la resultante del triángulo comprimido a un tercio de su profundidad desde la esquina. El centroide está a dos tercios. Corregido solo ese brazo son 9 925 kip·in, y el motor da 9 921.
- Parábola y meseta en un rectángulo: resultante y brazo en forma cerrada, con exponentes 2 y 1,4.
- L con hueco, sin simetría: las deformaciones de cada respuesta, sumadas en cuadros de 2,5 mm, dan las mismas fuerzas.
- Girar a la vez la sección y la demanda no cambia el resultado, a 1e-9, con cuatro curvas.
- Una viga del análisis con la armadura en la cara traccionada resiste, y con ella en la otra no: los ejes son los mismos.
- 69 912 demandas al azar en secciones rectangulares, circulares, en L y cuadriláteras, con armadura junto al contorno o al azar. Solo 15 quedan sin respuesta, todas en secciones con una sola barra y bloque de tensiones. La superficie completa, recorrida en 1 440 ángulos por 400 planos, no pasa a menos de 0,046 rad de esas demandas: la sección no puede resistir en esa dirección.
- Zonas y aceros: tracción y compresión puras a mano, y un núcleo del mismo hormigón no cambia nada.
- Servicio: viga fisurada con barras en una y en dos caras contra la ecuación de su eje neutro, a 1e-8. 20 000 estados al azar en equilibrio.
- Cortante, torsión y los dos juntos contra el equilibrio hecho a mano, con cotangentes 1,2, 1,5 y 2, y el tubo de una L esquina a esquina.
- `run` y `validate` rechazan los mismos errores y dicen la sección y la demanda.

## 8. Límites medidos

- Cerca de la compresión pura, la superficie de una sección muy asimétrica puede plegarse y un rayo cruzarla más de una vez. Se vio en 1 de 33 912 demandas, con cruces a menos de un 0,2 %.
- Tiempo por comprobación, en un núcleo: 30 µs con bloque y 33 µs con parábola en un rectángulo de 12 barras, unos 95 µs en un círculo y 245 µs con exponente distinto de 2. Las secciones que necesitan la rejilla tardan hasta 60 ms.
- El círculo es un polígono de 64 lados con la misma área; su inercia es la exacta a 1e-5.
- El estado de servicio es de carga corta: la fluencia entra solo si quien llama reduce el módulo.
- Los estribos son perpendiculares a la barra.
- No reparte la tracción longitudinal entre las barras: la da para que quien llama lo haga.
- El cortante en dos direcciones, el ángulo de las bielas, la separación de fisuras y la unión con el análisis están en `ENG-SEC-005.md`.
- No calcula la constante de torsión elástica.
