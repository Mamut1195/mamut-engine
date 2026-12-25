# Bitácora de sala limpia · ENG-ANL-018

- Ticket / PR: MAM-1055, aisladores sísmicos y disipadores que fluyen. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: `Isolator` en `engine-elements-spring`; `Element::isolator_state` en `engine-contracts`; `model.isolators` en `engine-input/1` e `isolator` de cada barra en `results/1`; `Structure::isolator` y `yielding_spring`.
- Fuentes permitidas usadas: el código y las bitácoras de este repositorio. No se abrió ningún libro, artículo, catálogo ni página externa. Que un núcleo de plomo fluye, que un plato esférico sube y que la fricción es proporcional al peso es conocimiento general.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: en `crates/engine-elements-spring/tests/isolator.rs`, `crates/engine-api/tests/isolators.rs` y `test_isolators` de Python.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Aislador

El eje es vertical. Con `h` la altura, Δ el movimiento del nudo superior respecto al inferior y `t = p·θ_abajo + (1−p)·θ_arriba` el giro del eje, donde `p` es `moment_at_bottom`:

`d = [Δx − h·ty, Δy + h·tx]`, `e = Δz + Δx·ty − Δy·tx − h(tx² + ty²)/2`.

Las fuerzas en los nudos son las derivadas de la energía respecto a `d` y `e`. Por eso el equilibrio se cumple en la forma desplazada: los dos extremos suman `V·h + P·d`, y `p` es la parte que toma el inferior. En un péndulo con el plato abajo, `p = 1`.

- Goma: `V = k·d`.
- Con plomo: se añade en paralelo una parte de rigidez `k₀ − k` cuya fuerza no pasa de `Q` en ninguna dirección, con retorno al círculo.
- Péndulo: el plato sube el peso `d²/2R`, así que `e` baja en `d²/2R` y aparece `V = P·d/R`. La fricción es la misma regla del círculo, con radio `μP`. No tira: si `e > 0` no hay fuerza.

La tangente es exacta y simétrica, salvo en el péndulo con fricción: el cambio de `μP` con el axil no es simétrico y se omite. `Element::symmetrized` lo marca y la mezcla de Anderson de `ENG-ANL-017` corrige la iteración. Las dos mitades de la matriz salen de la misma suma, porque el redondeo de dos órdenes distintos bastaba para rechazarla.

## 2. Disipadores

- Histerético: `spring.nonlinear` con `steel.bilinear_kinematic`, según una dirección fija. `yielding_spring` lo escribe en una llamada.
- Viscoso lineal y con potencia: los de `ENG-ANL-015` y `ENG-ANL-017`.

## 3. Comprobaciones

- Tangente contra diferencias centradas, con axil de compresión y de tracción y con los dos extremos girados.
- Equilibrio de fuerzas y momentos en la forma desplazada, a 1e-6.
- Área del ciclo, con error menor de 1e-5. En una recta oblicua, `4Q(d − d_y)`; en un círculo, `2πQ√(d² − d_y²)`, porque lo que fluye va por detrás del movimiento, a la distancia elástica `d_y`. Goma: cero. El recorrido se integra con 20 000 pasos por vuelta; con 6 000 el error es 2,1e-5.
- Por la API, un bloque empujado en oblicuo, ida, vuelta e ida, en los dos sentidos: fuerza de cada punto contra sus dos ramas, a 1e-5 de la resistencia, y momentos en la base contra `V·h + P·d`.
- Bloque con un sismo en X y otro en Y a la vez, contra diferencias centradas propias con pasos de 25 µs: menos de 2e-3 del máximo en todos los instantes, con plomo y con péndulo. Balance de energía a 1e-6.
- Tres péndulos bajo una viga: el primero se levanta y los otros toman lo que da la estática.
- El mismo péndulo en kN-m y en kip-in.
- Disipador inclinado en ciclos, contra sus dos ramas a 1e-6.

## 4. Límites

- La fricción no cambia con la velocidad, la presión ni la temperatura, y el plomo no se calienta. Conviene repetir el análisis con los valores altos y bajos de cada propiedad.
- La goma no se endurece con deformaciones grandes, ni pierde rigidez vertical al desplazarse.
- Los aisladores solo entran en `nonlinearStatic`, `pushover` y `timeHistory` con `nonlinear`. En los demás análisis se rechazan y el mensaje pide resortes con su rigidez efectiva.
- El amortiguamiento de Rayleigh con `stiffness` y el de los modos usan la rigidez inicial del aislador, que es alta: añaden un amortiguamiento que no existe. El proporcional a la masa también frena el edificio respecto al suelo.
