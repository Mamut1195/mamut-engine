# Bitácora de sala limpia · ENG-SEC-010

- Ticket / PR: MAM-1055, armadura de losas con torsión. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-23 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: módulo `slab` de `engine-design`, `mamut_engine.slabs`, `slabs` de `concrete_design` en `engine-input/1` y `concrete_slabs` en `results/1`.
- Fuentes permitidas usadas: ninguna externa. El criterio de Johansen y el planteamiento de Wood y Armer son conocimiento general. No se abrió ninguna norma.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-design/tests/slab.rs`, `crates/engine-api/tests/concrete_slabs.rs` y `bindings/python/tests/`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Problema

En un punto, la losa tiene los momentos por metro `M = [[Mx, Mxy], [Mxy, My]]`. Las barras de una cara van según los vectores unitarios `u₁` y `u₂`, con momentos resistentes `r₁` y `r₂` por metro perpendicular a cada una. Resisten juntas `R = r₁ u₁u₁ᵀ + r₂ u₂u₂ᵀ`. La cara positiva resiste si `nᵀ(R − M)n ≥ 0` en toda dirección `n`; la negativa, igual con `−M`.

## 2. Solución

Se escribe `M = a u₁u₁ᵀ + b u₂u₂ᵀ + c (u₁u₂ᵀ + u₂u₁ᵀ)`. Con `w₁` y `w₂` los vectores duales, `wᵢ·uⱼ = δᵢⱼ`: `a = w₁ᵀMw₁`, `b = w₂ᵀMw₂`, `c = w₁ᵀMw₂`. La condición queda en `r₁ ≥ a`, `r₂ ≥ b` y `(r₁ − a)(r₂ − b) ≥ c²`, para barras a cualquier ángulo. Con barras en x e y, `a = Mx`, `b = My` y `c = Mxy`.

La suma `r₁ + r₂`, proporcional al acero, es mínima con `r₁ − a = r₂ − b = |c|`. Si eso da `r₁ < 0`, se toma `r₁ = 0` y `r₂ = b + c²/|a|`, o cero si también es negativo. Igual al revés. Son las expresiones de Wood y Armer, con las barras en x e y como caso particular.

Para comprobar unas barras dadas, el uso es la inversa del mayor factor `s` con `R − sM` sin valores negativos. Con `r₁` y `r₂` positivos es el mayor valor propio de `[[a/r₁, c/√(r₁r₂)], [c/√(r₁r₂), b/r₂]]`, o cero si es negativo. Si una dirección no tiene barras, solo resiste cuando su `a` es negativo, y la otra necesita `b + c²/|a|`.

## 3. Momentos del análisis

Cada lámina da `Mx`, `My` y `Mxy` en sus ejes, positivos si estiran su cara +z. Las direcciones globales de las barras se proyectan sobre la lámina y se pasan a esos ejes, así que cada lámina tiene su ángulo. Si +z mira hacia arriba, los momentos cambian de signo para que los positivos estiren la cara inferior.

La resistencia de cada dirección es la de su sección con axil cero y la compresión hacia +z o hacia −z, dividida por su ancho. Con opciones se toma el menor acero que cubre el mayor momento pedido en cada cara. Eso basta en todos los puntos: si `R − M` no tiene valores negativos con los momentos pedidos ahí, tampoco los tiene con otros mayores.

Los extremos de un espectro no son simultáneos. Se prueban las ocho combinaciones de `Mx`, `My` y `Mxy`. Los momentos que unas barras resisten forman un conjunto convexo, así que resistir los vértices basta para todo lo que hay entre ellos.

## 4. Tracción en el plano, cortante, servicio y columnas

**Tracción.** Las fuerzas `[Nx, Ny, Nxy]` piden a las barras una tracción por metro `n₁` y `n₂` con la misma regla de la sección 2, aplicada a la tracción. La compresión cuenta como cero. Cada dirección resiste el momento `R(n)` de su sección con esa tracción centrada. En una losa con la misma armadura en las dos caras, a distancia `z`, coincide con repartir la fuerza y el momento entre dos caras: cada una pide `n/2 + m/z`.

`R(n)` se guarda en 17 puntos, de cero al 99,9 % de la tracción que agota las barras, y entre ellos va una recta. La curva es cóncava si el factor de la sección no cambia, así que la recta queda por debajo. Además nunca crece con la tracción. Por eso basta comprobar las parejas de tracción y momento que ninguna otra supera en las dos.

Con tracción, `R` de una cara puede ser negativo: barras cerca de la otra cara, tiradas a media altura, necesitan flexión que las estire. Entonces ningún reparto con `r ≥ 0` sirve, y se usa `r₁ = a + |c|`, `r₂ = b + |c|`, que cumple la sección 1 con cualquier signo. Al elegir barras se prueban los dos repartos y se toma el de menos acero. El uso es la inversa de la mayor escala que resiste con momentos y tracciones creciendo juntos.

**Cortante.** En barras perpendiculares el uso es `√((v₁/s₁)² + (v₂/s₂)²)`, con `s` la resistencia por metro de cada sección. Con resistencias iguales es el cortante principal `√(v₁² + v₂²)` entre `s`. Con barras oblicuas se compara el principal con la menor.

**Servicio.** La sección fisurada de cada dirección recibe el momento que piden sus barras con la torsión, y su tracción. La fisura es la que cruza esas barras.

**Columnas.** En la zona de las franjas, cada lámina toma en su centro la media de las fuerzas sobre la línea perpendicular a las barras, a lo ancho de la franja. Cada lámina pesa por el largo de línea que tiene dentro. No se compara nada entre las caras de la columna. Cada dirección tiene su propia línea, así que usa `a + |c|`, que no cuenta con la otra.

**Punzonamiento.** La fuerza y los momentos son la suma de lo que el nudo da a las láminas de la losa que lo tocan. Es lineal en la respuesta, así que con espectro sale de cada modo, sin restar extremos de la columna de arriba y la de abajo. El contorno y los huecos son los lados de lámina que nadie comparte. La mecánica del perímetro está en ENG-SEC-011.

## 5. Comprobaciones

- Casos a mano: torsión sola, torsión que se suma a las dos direcciones y momentos de signo contrario.
- Cuatro parejas de ángulos y cuatro estados, en las dos caras: las barras cubren el momento en 720 direcciones, y ningún reparto con un 0,2 % menos de acero lo hace.
- Unas barras dadas resisten justo hasta el factor calculado, en las mismas direcciones.
- Una losa de láminas con los ejes locales girados 30° pide lo mismo que sin girar.
- Placa apoyada en tres esquinas, con pares en dos bordes y una fuerza `P` en la esquina libre: flexión constante y torsión `P/2` por equilibrio. Cuatro láminas con ejes distintos, una mirando hacia abajo, dan lo pedido a mano a 1e-7, también con barras giradas, oblicuas y vistas desde abajo.
- Resistencia por metro de una sección de medio metro y uso combinado, a mano. Áreas a un 0,1 % por debajo y por encima de la necesaria: elige la segunda.
- Con espectro, lo mismo que al probar a mano las ocho combinaciones de cada punto.

- Tracción: sección con una sola capa y bloque de hormigón, a mano; dos capas que se agotan a tracción; la escala que da el uso deja la sección justo en su límite. En la placa, el determinante de la sección 2 a la escala del uso queda entre 1 y 1,001.
- Voladizo con carga y tracción en la punta: cortante, tensión de las barras y del hormigón, y fisura, con la sección fisurada resuelta por bisección en la prueba.
- Franja sobre una columna con momentos distintos en cada fila de láminas: la media coincide con el equilibrio a 1e-6.
- Losa sobre una columna central con otra encima que baja 500 kN: el punzonamiento ve solo los 160 kN de la losa. Con una fuerza a un lado, la tensión coincide con `V/(u d) + M c/J` a mano, y no cambia al girar los ejes. Un hueco quita justo la parte que tapa; en un borde y una esquina salen los perímetros cortos.
- Con espectro de seis modos y columnas arriba y abajo, el cortante dinámico es 406 501 N; la diferencia de los axiles ya combinados da 406 555 N y su suma 407 370 N.

## 6. Límites

- La compresión en el plano no se descuenta de las barras ni se compara con el hormigón.
- El cortante con estribos no añade tracción a las barras. En las franjas de las columnas se comprueba el punzonamiento, no el cortante en una dirección.
- La fisura se calcula por direcciones: en barras oblicuas a la fisura es una aproximación.
- El momento de cada barra lo da quien llama, con su brazo y sus factores; en Python y Rust sale de una sección de un metro.
- La losa debe poder girar lo suficiente para que las barras se repartan el momento. La armadura mínima que lo asegura la pone cada norma.
- El momento sobre una columna crece al afinar la malla: sin `bands` no tiene un valor propio. El ancho lo pone cada norma.
- El punzonamiento no descuenta la carga dentro del perímetro, y pide que el contorno de la losa no se toque a sí mismo.

## Losas con nervios

La lámina reparte cada nervio en su separación `s` (`ENG-ELM-015`). El momento por metro de una dirección, por `s`, es el de
un nervio, y su sección es la T de ancho `s` y canto `h` de nervio más losa. Sin nervios en esa dirección es una franja de la losa.

**Altura de las fuerzas.** El análisis da `N` y `M` respecto al plano de los nudos. A una altura `z₀` son `N` y `M − N z₀`. Cada
dirección usa el centro de su canto, donde `StripStrength` toma la tracción, esté donde esté el origen de la sección. La torsión `Mxy`
usa el centro de la losa maciza, porque `Nxy` va casi entero por ella. Con espectro, los extremos de `M − N z₀` se
toman con las dos fuerzas en sus peores signos, del lado seguro.

**Cortante.** Un nervio solo toma el cortante de su dirección, así que se compara `v₁ s` y `v₂ s` por separado y no el principal.

**Zona maciza.** El perímetro de punzonamiento se recorta con el contorno de todo el piso, también los nervios que
siguen a la losa. El borde entre la zona maciza y los nervios no es libre. Si el perímetro lo cruza, se
rechaza: fuera no hay una losa maciza que lo resista.

**No se calcula** la flexión de la losa de nervio a nervio, que la lámina no ve al repartirlos. Se comprueba como
una franja continua apoyada en los nervios.

Pruebas: momentos a media altura contra la cuenta a mano con fuerzas en el plano, cortante de nervios en dos direcciones,
zona maciza entre nervios con el perímetro completo de cuatro lados y los 160 kN de su carga, y el rechazo de secciones de
otras medidas, al revés o con barras que no siguen los nervios.

## Flecha con fisuras, fluencia y retracción

**Franjas.** Cada dirección se curva como su sección, con la deformación media de `ENG-SEC-006`. Con `m = |M| + |Mxy|`, el momento
que ven sus fisuras, la curvatura es `κ = k(m) M + κ_r`: `k` va de la sección entera, `k₀`, a la fisurada, y `κ_r` es la
retracción que frenan las barras. La fluencia divide el módulo por `1 + φ`. La parte fisurada sale de la sección sin fluencia,
porque las fisuras se abren al cargar, y no baja de la que dejó un estado anterior.

**Placa.** Sin fisuras, la flexibilidad de la lámina guarda su coeficiente de Poisson y su proporción entre matrices, y toma el
tamaño de `k₀`. Las fisuras suman `kᵢ − k₀ᵢ` a la curvatura de su dirección, a media altura de cada nervio.

**Torsión.** Una torsión `T` son dos momentos `±T` a 45°. Si las barras forman 45° con la fisura, su rigidez es la mitad, así que
cada momento curva `2 (k − k₀) T` más. El giro `κxy` es la suma de los dos: `4 (k − k₀) T`. Con una sola dirección fisurada, el
momento y la curvatura principales con los mismos ejes dan `2 (k_a − k₀) T`. La regla `2 Σ(kᵢ − k₀ᵢ)` cumple los dos casos.
Un momento abre una cara y una torsión las dos. Con `|T| > |M|`, `k` y `κ_r` son la media de ambas caras, con peso
`(1 − |M|/|T|)/2` para la que el momento no tracciona. Así nada salta cuando `M` cambia de signo en una esquina.

**Solución.** En cada vuelta la lámina lleva la recta de `κ_r` a `κ(M)`, tomada en la curvatura de la vuelta anterior (método de
Kačanov): estable porque la sección solo se ablanda, pero lento junto a la fisuración. El método de Anderson (1965) lo acelera
con las ocho últimas vueltas. Con la recta tangente oscilaba. Para cuando la flecha cambia menos de 1e-6.
La media de varias vueltas puede alejarse. Si el cambio de las curvaturas supera al mayor de las tres vueltas anteriores,
se vuelve a la última y se da desde ella una vuelta sola. Sin eso, una placa apoyada con cargas poco mayores que la
que la fisura agotaba las 200 vueltas en 7 de 24 casos. Con ello convergen todos, con la misma flecha que dan las
vueltas una a una.
La primera fisura se abre mientras la tracción crece un 5 %. Sin eso, con `β < 1` la curvatura salta en un solo momento y
una zona de losa en ese momento no tiene equilibrio.

**Tracción en el plano.** Suma su tensión a la del momento al abrir las fisuras, y no curva la franja aunque sus barras no estén
a media altura: esa curvatura cambia de lado a la vez que el momento, y las vueltas saltaban entre las dos caras. Por lo mismo,
`κ_r` pasa de una cara a la otra poco a poco cuando `|M|` baja del 20 % del momento que fisura, con peso
`(1 − |M|/0,2 M_cr)/2` para la cara que `M` no tracciona. Una reticular con viguetas y columnas, con 300 kN/m sobre una malla
de una sola capa, agotaba 200 vueltas, y así se para en 44 como mucho.

**Barras que ceden.** Con `service_yield`, el acero es recto hasta esa tensión y constante después. `k(m)` es la de la sección
fisurada hasta el momento en que cede una barra, y desde ahí la que equilibra la sección. El momento que da una curvatura se busca
entre cero y el de la sección entera; uno que la sección no equilibra es demasiado grande. `κ_r` se toma con el momento en que cede la
barra, porque lo que crece después es la curvatura entera. La retracción acorta las barras antes de cargar, así que ceden con su
tensión total.

**Vigas y columnas.** Con `with_members`, la barra se curva `κ = S M + κ_r` alrededor de sus dos ejes. `M` son los momentos de la
vuelta y `S = W + e eᵀ/(e·M)`: `W` es la flexibilidad de la sección entera y `e` lo que suman las fisuras, así que `S M` es la
curvatura exacta y `S` es simétrica. El axil de compresión entra en la sección; el de tracción solo abre fisuras, como en la losa. La
curvatura que excede a la elástica, `ΔS M + κ_r`, gira los extremos de una barra biapoyada

`s = C m + s₀`, con `C = ∫ a aᵀ ΔS dx`, `s₀ = ∫ a (ΔS M₀ + κ_r) dx` y `a = [−(1−ξ), ξ]`,

donde `m` son los momentos en los extremos y `M₀` los de las cargas en el tramo. La barra elástica ve `u − P s`. Al eliminar `s`,
`K' = K − K P (I + C PᵀKP)⁻¹ C PᵀK` y `f' = f − K P (I + C PᵀKP)⁻¹ (C Pᵀf − s₀)`. `P` gira el nudo y lo mueve lo que su brazo
rígido movería el extremo. Así sirve cualquier barra elástica, con sus brazos, articulaciones y cortante, sin otra formulación. Las
integrales usan dos puntos de Gauss en tramos no más largos que el canto, cortados donde cambia la sección o la carga. Las
fisuras se guardan por cara. Un momento entre dos ejes cuenta con cada cara según lo que la curva; con una sola cara, una columna
de esquina a 45° saltaba de una a otra sin asentarse.

**Varios armados.** Con `with_slabs`, cada lámina se curva con las secciones de su armado, ya elegidas, y todas entran en la
misma solución. La flecha se da en los nudos de todos ellos.

Pruebas: un voladizo fisurado, con fluencia y con fisuras de otra carga, contra la suma a mano, a 1e-5, con los ejes girados;
otro partido en dos armados con distinto acero;
lo mismo con nervios; la retracción sola; una tracción que abre las fisuras; una franja con los extremos fijos, traccionada y
con retracción, que se asienta; la rigidez de una barra. Losa cuadrada sin tracción contra `reinforced`
(`ENG-ELM-018`), que integra el espesor: apoyada, −7 %, −3 % y +1 % con barras a 0°, 22,5° y 45°; empotrada, +2 %, +2 % y +1 %. Las
de 22,5° y las empotradas no están entre las pruebas guardadas.

Una franja con barras que ceden, a 1e-4, y con más carga de la que resiste, que da error. Un voladizo con carga en el tramo,
fluencia, retracción y fisuras de otra carga, en una y en tres barras y con un brazo rígido, y una barra con un extremo guiado,
cuyos momentos dependen de sus fisuras: contra la integral a mano de sus secciones, a 2e-3 y 3e-3. Una placa justo por encima
de la fisuración. Una franja con los dos extremos fijos, cuyo mecanismo a mano son tres rótulas entre centros de láminas: se
asienta con el 85 % de su carga, cuando ya cedió un extremo, y da error con el 103 %. Fuera de las guardadas, un piso de dos por
dos vanos de 6 m con vigas y columnas que se fisuran se asienta con 20,5 kN/m² y no con 22.

Donde las barras ceden, el momento se queda en lo que resiste la sección y la curvatura crece en cada vuelta. Así el momento pasa a
otras zonas, y una carga que nada equilibra no se asienta nunca. Con la curvatura acotada, un voladizo cargado un 20 % por encima de
lo que resisten sus barras se asentaba con una flecha falsa.

Límites: el resto de la estructura es lineal, y también la torsión y el axil de las barras que se fisuran; no cuenta la
compresión que dan los bordes fijos ni el
acortamiento de la retracción en el plano. El momento de cada lámina es el de su centro: con la carga
justo por encima de la fisuración, la losa de 6 m dio 10,0, 11,0, 13,8 y 17,0 mm con 6, 12, 24 y 48 láminas por lado.

## Tracción del cortante en las barras

Con `shear_tension`, el cortante total `v = √(v₁² + v₂²)` de cada punto se lleva a la celosía de la sección,
que pide una tracción `(v − v_c)·cot θ` por metro a media altura, la misma regla de vigas y muros (`ENG-SEC-005`). Cada
dirección de barras toma la parte `vᵢ/v`; si las barras no son perpendiculares, cada una toma toda, del lado seguro.
El aporte `v_c` del hormigón se descuenta del cortante total y no de cada componente: descontarlo dos veces
dejaría la tracción por debajo de la real. Los estribos se eligen antes que las barras y no dependen de ellas, así que la
tracción se conoce antes de elegirlas. Con `plain` no hay celosía y no se suma nada. En las franjas sobre columnas
tampoco, porque allí la losa punzona.

Prueba: un voladizo con cortante da el mismo uso que otro sin esta opción y con esa tracción aplicada en su plano, y con
las barras giradas la tracción se reparte 0,6 y 0,8.
