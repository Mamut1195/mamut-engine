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

### Cuánto dejan fuera

El movimiento reducido solo cumple las ecuaciones proyectadas. En cada instante leído se forma el residuo de las completas, `r = −(M a + D(v) + P(u) − P(u₀))`. Las cargas no hacen falta: `K⁻¹f` está en los vectores. De `r` se quita lo que los vectores ven, `r' = r − KΦ(Φᵀr)`, que incluye el pequeño desequilibrio de HHT, y se resuelve `K e = r'` con la factorización que ya existe. `e` es lo que las fuerzas sin equilibrar moverían la estructura de forma estática. Si es cero en todo instante, el movimiento es el de la integración directa. Como `ΦᵀKΦ = I`:

`ritz_residual = √(máx eᵀKe / máx qᵀq)`, con los dos máximos en el tiempo.

Cuesta una sustitución y dos productos por instante leído. No es una cota: una forma que falta y resuena con el sismo se mueve más que `e`, y un pico entre dos instantes leídos no se ve.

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

Es el mayor error en 300 instantes frente a la integración directa, entre el máximo. Cerca del mínimo el resultado no sirve; la sección 6 da el aviso. En un edificio blando, cuyo periodo es mucho mayor que el del sismo, hacen falta casi todos.

Tiempos en release, con 15 pisos, 796 barras y 20 aisladores, 100 instantes leídos:

| Pasos por instante | Directa | FNA, 80 vectores |
| --- | --- | --- |
| 1 | 3,4 s | 3,1 s |
| 20 | 11,7 s | 3,0 s |

Un paso directo cuesta unos 4 ms; el de FNA no se distingue del ruido. Lo demás es leer y escribir el modelo entero en cada instante, igual en los dos. FNA compensa con muchos pasos por instante.

## 6. Aviso de pocos vectores

`API-W-RITZ-VECTORS` salta con `ritz_residual` por encima de 2e-3. El umbral sale de comparar FNA con la integración directa en 21 edificios de 286 a 796 barras y 124 cálculos con distinto número de vectores, de 300 instantes. Todos salen de la misma planta de 4 × 3 vanos: cambian los pisos, la rigidez, los aisladores, el amortiguamiento, el diafragma y el sismo. El umbral no se ha medido en otras plantas, salvo en el edificio de tres pisos de la sección 4. Movimiento es el mayor error en el techo y en la base; cortante, en la base; aceleración, en el techo; los cuatro en X y en Y y entre el máximo de la directa.

| Edificio | Último con aviso: vectores, `ritz_residual`, movimiento, cortante, aceleración | Primero sin aviso |
| --- | --- | --- |
| 15 pisos, secciones × 40 | 80: 3,4e-3, 4,9e-3, 6,3e-3, 4,6e-2 | 90: 2,6e-4, 2,1e-4, 2,4e-4, 6,8e-3 |
| 15 pisos, muy blando | 100: 2,8e-3, 3,0e-2, 2,8e-2, 1,7e-2 | 120: 1,4e-8, 1,8e-6, 4,4e-7, 1,2e-6 |
| 5 pisos, secciones × 6 | 74: 5,4e-3, 1,3e-2, 3,4e-2, 7,6e-2 | 76: 1,8e-3, 2,3e-3, 4,5e-3, 2,1e-2 |
| 5 pisos, blando | 76: 1,1e-2, 2,7e-2, 5,5e-2, 3,5e-2 | 78: 6,1e-14, 5,5e-8, 1,4e-7, 3,0e-7 |
| 5 pisos, secciones × 40 | 70: 3,3e-3, 5,0e-3, 1,1e-2, 1,4e-1 | 72: 7,7e-4, 5,4e-4, 9,2e-4, 3,6e-2 |
| 5 pisos, sin amortiguamiento de modos | 74: 4,5e-3, 1,2e-2, 3,8e-2, 8,3e-2 | 76: 1,6e-3, 2,6e-3, 5,2e-3, 2,0e-2 |
| 5 pisos, seno de 8 Hz | 74: 3,9e-3, 8,6e-3, 4,4e-3, 1,6e-2 | 76: 1,1e-3, 3,0e-3, 9,9e-4, 5,5e-3 |
| 5 pisos, seno de 3 Hz | 72: 5,2e-3, 3,1e-2, 3,1e-2, 4,3e-2 | 74: 1,4e-3, 1,2e-2, 1,2e-2, 3,4e-2 |
| 5 pisos, base fija, amortiguadores 0,4 | 12: 2,6e-3, 1,6e-3, 3,1e-2, 4,4e-2 | 14: 4,0e-4, 1,6e-4, 6,3e-3, 9,3e-3 |
| 15 pisos, base fija, amortiguadores 0,4 | 30: 4,9e-3, 2,5e-3, 2,8e-2, 4,7e-2 | 35: 1,7e-3, 6,0e-4, 1,1e-2, 2,1e-2 |
| 5 pisos, con masa y sismo verticales | 78: 3,3e-3, 4,3e-3, 9,5e-3, 4,0e-2 | — |
| 10 pisos, aisladores × 3 | 80: 2,4e-3, 1,0e-2, 7,5e-3, 4,9e-2 | 85: 2,7e-4, 4,1e-4, 3,0e-4, 3,4e-3 |
| 10 pisos, aisladores × 0,4 | 80: 7,1e-3, 1,8e-2, 4,9e-2, 1,2e-1 | 85: 6,3e-4, 1,6e-3, 3,7e-3, 1,2e-2 |
| 10 pisos, seno de 6 Hz | 75: 2,3e-2, 6,4e-2, 5,2e-2, 1,1e-1 | 80: 1,2e-3, 1,4e-3, 9,7e-4, 7,8e-3 |
| 5 pisos, sin piso rígido | 120: 2,5e-2, 1,5e-1, 2,2e-1, 5,2e-1 | 140: 1,3e-3, 3,2e-3, 4,1e-3, 5,2e-2 |
| 5 pisos, pulso de 40 ms | 72: 3,3e-3, 1,0e-2, 5,6e-2, 1,9e-1 | 74: 6,8e-4, 1,5e-3, 7,1e-3, 5,0e-2 |
| 15 pisos, base fija, seno de 12 Hz | 35: 8,5e-2, 5,8e-1, 7,8e-1, 7,2e-1 | 40: 8,3e-5, 9,9e-5, 4,6e-4, 3,5e-4 |
| 5 pisos, base fija, seno de 15 Hz | 14: 1,1e-1, 4,7e-1, 8,1e-1, 7,5e-1 | 16: 1,3e-8, 2,7e-6, 8,4e-7, 9,8e-7 |
| 10 pisos, seno de 10 Hz | 76: 1,2e-1, 9,4e-1, 1,0e0, 1,4e0 | 80: 1,1e-3, 1,4e-3, 1,6e-3, 5,3e-3 |
| 5 pisos, sin piso rígido, vertical | 140: 4,2e-3, 1,4e-2, 1,7e-2, 1,1e-1 | 160: 1,2e-3, 3,7e-3, 3,3e-3, 4,3e-2 |
| 15 pisos, base fija, sin amortiguamiento de modos | 30: 4,7e-3, 2,2e-3, 2,4e-2, 4,4e-2 | 35: 1,7e-3, 5,4e-4, 9,6e-3, 1,9e-2 |

Con 5 % de error en cualquiera de las cuatro medidas como frontera:

| Umbral | Casos sin aviso | Error mayor del 5 % sin aviso | Aviso con error menor del 5 % |
| --- | --- | --- | --- |
| 1e-3 | 42 | 0 | 18 |
| 2e-3 | 52 | 1 | 9 |
| 3e-3 | 55 | 1 | 6 |
| 5e-3 | 65 | 6 | 1 |

- Con 2e-3, el único fallo no detectado es una aceleración con 5,2 % (5 pisos sin piso rígido, 140 vectores). Sin aviso, el peor movimiento y el peor cortante tienen un 1,2 %.
- Los nueve avisos de más tienen errores del 1,6 al 4,9 %, casi todos en la aceleración. Con 80 vectores en el edificio de la sección 5 el aviso salta por eso: el cortante ya está al 0,6 % y la aceleración al 4,6 %.
- Con 3e-3 los fallos son los mismos y quedan sin aviso cortantes con un 3 %. Con 5e-3 ya se escapan cortantes con un 8 % y aceleraciones con un 28 %.
- El error es mayor que el indicador: hasta 22 veces en el cortante y 74 en la aceleración, donde el indicador pasa de 1e-4. Por eso el mensaje no lo presenta como el error.
- El mismo residuo entre la energía de la inercia, en vez de la del movimiento, separa peor: un mismo valor de 4e-3 da entre un 5 y un 13 % en el cortante. El cortante basal de `e` no sirve en un edificio aislado: es cero, porque las fuerzas de los aisladores están todas en los vectores.

Ampliar la base sola hasta que se estabilice pide repetir la integración entera con cada tamaño, o cambiar de coordenadas a mitad del cálculo. El aviso evita ese coste y deja a quien llama el número de vectores.
## 7. Límites

- La fricción no cambia con la velocidad, la presión ni la temperatura, y el plomo no se calienta. Conviene repetir el análisis con los valores altos y bajos de cada propiedad.
- La goma no se endurece con deformaciones grandes, ni pierde rigidez vertical al desplazarse.
- Los aisladores solo entran en `nonlinearStatic`, `pushover` y `timeHistory` con `nonlinear`. En los demás análisis se rechazan y el mensaje pide resortes con su rigidez efectiva.
- El amortiguamiento de Rayleigh con `stiffness` y el de los modos usan la rigidez inicial del aislador, que es alta: añaden un amortiguamiento que no existe. El proporcional a la masa también frena el edificio respecto al suelo.
- En FNA solo pueden ser no lineales los aisladores, los resortes y los amortiguadores. Fibras, rótulas, láminas `reinforced`, suelo que se levanta y `second_order` se rechazan: sus formas cambian con el daño y pocos vectores no las tienen. El momento del peso sobre el aislador sí cuenta.
- `ritz_residual` no es el error, y puede ser mucho menor que él. El error exacto solo se conoce repitiendo con más vectores. Las aceleraciones y las fuerzas de los pisos lo notan antes que los desplazamientos.
- Leer todo el modelo en cada instante sí depende del tamaño.
