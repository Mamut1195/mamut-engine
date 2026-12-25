# Bitácora de sala limpia · ENG-ANL-018

- Ticket / PR: MAM-1055, aisladores sísmicos, disipadores que fluyen y análisis no lineal rápido (FNA). Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: `Isolator` en `engine-elements-spring`; `Element::isolator_state` en `engine-contracts`; `model.isolators` en `engine-input/1` e `isolator` de cada barra en `results/1`; `Structure::isolator` y `yielding_spring`; `ritz_vectors` de `NonlinearHistoryOptions` y de `nonlinear` en `timeHistory`.
- Fuentes permitidas usadas: el código y las bitácoras de este repositorio. No se abrió ningún libro, artículo, catálogo ni página externa. Que un núcleo de plomo fluye, que un plato esférico sube y que la fricción es proporcional al peso es conocimiento general, como los vectores de Ritz que parten de las cargas.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: en `crates/engine-elements-spring/tests/isolator.rs`, `crates/engine-analysis/tests/dynamics/nonlinear.rs`, `crates/engine-api/tests/isolators.rs` y `test_isolators` de Python.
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

## 3. Análisis no lineal rápido

El movimiento es `u = u₀ + Φ q`, con `u₀` el equilibrio con la gravedad. Las ecuaciones de `ENG-ANL-017` se multiplican por `Φᵀ`, y las integra el mismo código: misma regla, tolerancia, división de pasos, balance de energía y causa de parada. La parte lineal se vuelve matrices pequeñas y constantes. Solo se evalúan los elementos no lineales, así que un paso no depende del tamaño del edificio.

No es la variante que resuelve cada modo por separado y pasa las fuerzas no lineales al segundo miembro. Aquí la tangente reducida es exacta, por lo que converge como Newton, y con todos los vectores es la integración directa. Eso permite comprobarla sin otro programa.

Vectores:

- Primero `K⁻¹f`, con `K` la rigidez después de la gravedad y `f` cada carga, la inercia de cada movimiento del suelo, cada amortiguador y cada fuerza que un elemento no lineal puede hacer, que son las columnas de su tangente. Lo que hacen de forma estática es exacto.
- Después, los modos más lentos con esa misma `K`. Si se piden muchos respecto a los que hay, salen de la flexibilidad `F` de los grados con masa: `M F M x = ω⁻² M x`, y la forma es `K⁻¹M x`.
- Al final, si queda sitio, `K⁻¹M` por los anteriores, hasta el número pedido o hasta que no haya formas nuevas.
- Cumplen `φᵢᵀKφⱼ = δᵢⱼ`. Con la masa no se puede, porque un nudo puede no tenerla. Un vector del que queda menos de 1e-7 de su norma, después de quitar los anteriores, no es nuevo.
- Con menos vectores que los del primer grupo, el análisis se rechaza y dice cuántos hacen falta.

## 4. Comprobaciones

- Tangente contra diferencias centradas, con axil de compresión y de tracción y con los dos extremos girados.
- Equilibrio de fuerzas y momentos en la forma desplazada, a 1e-6.
- Área del ciclo, con error menor de 1e-5. En una recta oblicua, `4Q(d − d_y)`; en un círculo, `2πQ√(d² − d_y²)`, porque lo que fluye va por detrás del movimiento, a la distancia elástica `d_y`. Goma: cero. El recorrido se integra con 20 000 pasos por vuelta; con 6 000 el error es 2,1e-5.
- Por la API, un bloque empujado en oblicuo, ida, vuelta e ida, en los dos sentidos: fuerza de cada punto contra sus dos ramas, a 1e-5 de la resistencia, y momentos en la base contra `V·h + P·d`.
- Bloque con un sismo en X y otro en Y a la vez, contra diferencias centradas propias con pasos de 25 µs: menos de 2e-3 del máximo en todos los instantes, con plomo y con péndulo. Balance de energía a 1e-6.
- Tres péndulos bajo una viga: el primero se levanta y los otros toman lo que da la estática.
- El mismo péndulo en kN-m y en kip-in.
- Disipador inclinado en ciclos, contra sus dos ramas a 1e-6.
- FNA con todos los vectores, igual a la integración directa a 1e-7 en movimiento, fuerzas de amortiguadores y cortante: cadena con un nudo sin masa, un resorte que fluye, amortiguador con potencia, Rayleigh, amortiguamiento de una forma, gravedad, sismo y una carga súbita, con HHT.
- FNA en un edificio excéntrico de tres pisos sobre tres tipos de aisladores y con una riostra que fluye: con 20 vectores, 8e-3 en desplazamientos y 4e-2 en cortante basal; con 24, 3e-4 y 9e-4; con los 26 que hay, 2e-8.

## 5. Un error corregido y tiempos

La primera versión no usaba modos: completaba la base con `K⁻¹M` por todo el primer grupo. Con 20 aisladores ese grupo tiene unas 65 formas, así que los primeros modos del edificio llegaban tarde. En 15 pisos, 80 vectores daban un 45 % de error en el desplazamiento. Con los modos, y secciones más rígidas, propias de un edificio aislado:

| Vectores | Techo | Base | Cortante | Aceleración del techo |
| --- | --- | --- | --- | --- |
| 70 | 1,7e-1 | 3,0e-1 | 3,0e-1 | 6,6e-1 |
| 80 | 1,7e-3 | 3,6e-3 | 6,8e-3 | 7,9e-2 |
| 90 | 1,8e-4 | 2,8e-4 | 8,3e-4 | 2,1e-2 |
| 100 | 1,4e-6 | 3,6e-6 | 6,1e-6 | 5,4e-4 |

Es el mayor error en 300 instantes frente a la integración directa, entre el máximo. Cerca del mínimo el resultado no sirve, y nada lo avisa: por eso la guía pide repetir con más. En un edificio blando, cuyo periodo es mucho mayor que el del sismo, hacen falta casi todos.

Tiempos en release, con 15 pisos, 796 barras y 20 aisladores, 100 instantes leídos:

| Pasos por instante | Directa | FNA, 80 vectores |
| --- | --- | --- |
| 1 | 3,4 s | 3,1 s |
| 20 | 11,7 s | 3,0 s |

Un paso directo cuesta unos 4 ms; el de FNA no se distingue del ruido. Lo demás es leer y escribir el modelo entero en cada instante, igual en los dos. FNA compensa con muchos pasos por instante.

## 6. Límites

- La fricción no cambia con la velocidad, la presión ni la temperatura, y el plomo no se calienta. Conviene repetir el análisis con los valores altos y bajos de cada propiedad.
- La goma no se endurece con deformaciones grandes, ni pierde rigidez vertical al desplazarse.
- Los aisladores solo entran en `nonlinearStatic`, `pushover` y `timeHistory` con `nonlinear`. En los demás análisis se rechazan y el mensaje pide resortes con su rigidez efectiva.
- El amortiguamiento de Rayleigh con `stiffness` y el de los modos usan la rigidez inicial del aislador, que es alta: añaden un amortiguamiento que no existe. El proporcional a la masa también frena el edificio respecto al suelo.
- En FNA solo pueden ser no lineales los aisladores, los resortes y los amortiguadores. Fibras, rótulas, láminas `reinforced`, suelo que se levanta y `second_order` se rechazan: sus formas cambian con el daño y pocos vectores no las tienen. El momento del peso sobre el aislador sí cuenta.
- El error de usar pocos vectores se conoce repitiendo con más. Las aceleraciones y las fuerzas de los pisos lo notan antes que los desplazamientos.
- Leer todo el modelo en cada instante sí depende del tamaño.
