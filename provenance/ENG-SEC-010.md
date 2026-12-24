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

## 4. Comprobaciones

- Casos a mano: torsión sola, torsión que se suma a las dos direcciones y momentos de signo contrario.
- Cuatro parejas de ángulos y cuatro estados, en las dos caras: las barras cubren el momento en 720 direcciones, y ningún reparto con un 0,2 % menos de acero lo hace.
- Unas barras dadas resisten justo hasta el factor calculado, en las mismas direcciones.
- Una losa de láminas con los ejes locales girados 30° pide lo mismo que sin girar.
- Placa apoyada en tres esquinas, con pares en dos bordes y una fuerza `P` en la esquina libre: flexión constante y torsión `P/2` por equilibrio. Cuatro láminas con ejes distintos, una mirando hacia abajo, dan lo pedido a mano a 1e-7, también con barras giradas, oblicuas y vistas desde abajo.
- Resistencia por metro de una sección de medio metro y uso combinado, a mano. Áreas a un 0,1 % por debajo y por encima de la necesaria: elige la segunda.
- Con espectro, lo mismo que al probar a mano las ocho combinaciones de cada punto.

## 5. Límites

- Solo flexión y torsión. No incluye las fuerzas en el plano de la losa, el cortante ni el punzonamiento.
- El momento de cada barra lo da quien llama, con su brazo y sus factores; en Python y Rust sale de una sección de un metro.
- La losa debe poder girar lo suficiente para que las barras se repartan el momento. La armadura mínima que lo asegura la pone cada norma.
- El momento sobre una columna crece al afinar la malla. El centro de cada lámina o una franja lo promedian; el ancho lo pone cada norma.
- No comprueba fisuras en servicio. La tensión en el plano se da, pero no se suma.
