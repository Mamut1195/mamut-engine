# Bitácora de sala limpia · ENG-SEC-010

- Ticket / PR: MAM-1055, armadura de losas con torsión. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-23 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: módulo `slab` de `engine-design` y `mamut_engine.slabs`.
- Fuentes permitidas usadas: ninguna externa. El criterio de Johansen y el planteamiento de Wood y Armer son conocimiento general. No se abrió ninguna norma.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-design/tests/slab.rs` y `bindings/python/tests/`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Problema

En un punto, la losa tiene los momentos por metro `M = [[Mx, Mxy], [Mxy, My]]`. Las barras de una cara van según los vectores unitarios `u₁` y `u₂`, con momentos resistentes `r₁` y `r₂` por metro perpendicular a cada una. Resisten juntas `R = r₁ u₁u₁ᵀ + r₂ u₂u₂ᵀ`. La cara positiva resiste si `nᵀ(R − M)n ≥ 0` en toda dirección `n`; la negativa, igual con `−M`.

## 2. Solución

Se escribe `M = a u₁u₁ᵀ + b u₂u₂ᵀ + c (u₁u₂ᵀ + u₂u₁ᵀ)`. Con `w₁` y `w₂` los vectores duales, `wᵢ·uⱼ = δᵢⱼ`: `a = w₁ᵀMw₁`, `b = w₂ᵀMw₂`, `c = w₁ᵀMw₂`. La condición queda en `r₁ ≥ a`, `r₂ ≥ b` y `(r₁ − a)(r₂ − b) ≥ c²`, para barras a cualquier ángulo. Con barras en x e y, `a = Mx`, `b = My` y `c = Mxy`.

La suma `r₁ + r₂`, proporcional al acero, es mínima con `r₁ − a = r₂ − b = |c|`. Si eso da `r₁ < 0`, se toma `r₁ = 0` y `r₂ = b + c²/|a|`, o cero si también es negativo. Igual al revés. Son las expresiones de Wood y Armer, con las barras en x e y como caso particular.

Para comprobar unas barras dadas, el uso es la inversa del mayor factor `s` con `R − sM` sin valores negativos. Con `r₁` y `r₂` positivos es el mayor valor propio de `[[a/r₁, c/√(r₁r₂)], [c/√(r₁r₂), b/r₂]]`, o cero si es negativo. Si una dirección no tiene barras, solo resiste cuando su `a` es negativo, y la otra necesita `b + c²/|a|`.

## 3. Comprobaciones

- Casos a mano: torsión sola, torsión que se suma a las dos direcciones y momentos de signo contrario.
- Cuatro parejas de ángulos y cuatro estados, en las dos caras: las barras cubren el momento en 720 direcciones, y ningún reparto con un 0,2 % menos de acero lo hace.
- Unas barras dadas resisten justo hasta el factor calculado, en las mismas direcciones.
- Una losa de láminas con los ejes locales girados 30° pide lo mismo que sin girar.

## 4. Límites

- Solo flexión y torsión. No incluye las fuerzas en el plano de la losa ni el cortante.
- El momento de cada barra lo da quien llama, con su brazo y sus factores; en Python y Rust sale de una sección de un metro.
- La losa debe poder girar lo suficiente para que las barras se repartan el momento. La armadura mínima que lo asegura la pone cada norma.
- Todavía no lee las láminas del análisis por su cuenta ni está en JSON o TOML.
