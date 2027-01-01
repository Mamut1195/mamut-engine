# Bitácora de sala limpia · ENG-ANL-018

- Ticket / PR: MAM-1055, aisladores sísmicos, disipadores que fluyen y análisis no lineal rápido (FNA). Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: `Isolator` en `engine-elements-spring`; `Element::isolator_state` en `engine-contracts`; `model.isolators` en `engine-input/1` e `isolator` de cada barra en `results/1`; `Structure::isolator` y `yielding_spring`; `ritz_vectors` y `ritz_tolerance` de `NonlinearHistoryOptions` y de `nonlinear` en `timeHistory`, y `ritz_error` en sus resultados.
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

Cuesta una sustitución y dos productos por instante leído. No es una cota ni el error: una forma que falta y resuena con el sismo se mueve más que `e`. El error se mide aparte, en la sección 6.

## 4. Comprobaciones

- Tangente contra diferencias centradas, con axil de compresión y de tracción y con los dos extremos girados.
- Equilibrio de fuerzas y momentos en la forma desplazada, a 1e-6.
- Área del ciclo, con error menor de 1e-5. En una recta oblicua, `4Q(d − d_y)`; en un círculo, `2πQ√(d² − d_y²)`, porque lo que fluye va por detrás del movimiento, a la distancia elástica `d_y`. Goma: cero. El recorrido se integra con 20 000 pasos por vuelta; con 6 000 el error es 2,1e-5.
- Por la API, un bloque empujado en oblicuo, ida, vuelta e ida, en los dos sentidos: fuerza de cada punto contra sus dos ramas, a 1e-5 de la resistencia, y momentos en la base contra `V·h + P·d`.
- Bloque con un sismo en X y otro en Y a la vez, contra diferencias centradas propias con pasos de 25 µs: menos de 2e-3 del máximo en todos los instantes, con plomo y con péndulo. Balance de energía a 1e-6.
- Tres péndulos bajo una viga: el primero se levanta y los otros toman lo que da la estática.
- El mismo péndulo en kN-m y en kip-in.
- Historia de un aislador en el tiempo: su desplazamiento es el del bloque, su fuerza la del suelo y su trabajo toda la energía de deformación. La línea entre sus extremos gira más de 0,1 rad y no detiene la respuesta.
- Con vectores, el trabajo de los aisladores y el del resto suman el total a 1e-9, también con 18; con todos, el de los aisladores es el de la integración directa a 1e-5.
- Disipador inclinado en ciclos, contra sus dos ramas a 1e-6.
- FNA con todos los vectores, igual a la integración directa a 1e-7 en movimiento, fuerzas de amortiguadores y cortante: cadena con un nudo sin masa, un resorte que fluye, amortiguador con potencia, Rayleigh, amortiguamiento de una forma, gravedad, sismo y una carga súbita, con HHT.
- FNA en un edificio excéntrico de tres pisos sobre tres tipos de aisladores y con una riostra que fluye: con 20 vectores, 8e-3 en desplazamientos y 4e-2 en cortante basal; con 24, 3e-4 y 9e-4, pero 2e-1 en las aceleraciones; con los 26 que hay, 2e-8. `ritz_error` coincide con el error contra la integración directa en menos del 2 % de su valor, en los 16 nudos.

## 5. Un error corregido y tiempos

La primera versión no usaba modos: completaba la base con `K⁻¹M` por todo el primer grupo. Con 20 aisladores ese grupo tiene unas 65 formas, así que los primeros modos del edificio llegaban tarde. En 15 pisos, 80 vectores daban un 45 % de error en el desplazamiento. Con los modos, y secciones más rígidas, propias de un edificio aislado:

| Vectores | Techo | Base | Cortante | Aceleración del techo |
| --- | --- | --- | --- | --- |
| 70 | 1,7e-1 | 3,0e-1 | 3,0e-1 | 6,6e-1 |
| 80 | 1,7e-3 | 3,6e-3 | 6,8e-3 | 7,9e-2 |
| 90 | 1,8e-4 | 2,8e-4 | 8,3e-4 | 2,1e-2 |
| 100 | 1,4e-6 | 3,6e-6 | 6,1e-6 | 5,4e-4 |

Es el mayor error en 300 instantes frente a la integración directa, entre el máximo. Cerca del mínimo el resultado no sirve; la sección 6 mide el error. En un edificio blando, cuyo periodo es mucho mayor que el del sismo, hacen falta casi todos.

Tiempos en release, con 15 pisos, 796 barras y 20 aisladores, 100 instantes leídos:

| Pasos por instante | Directa | FNA, 80 vectores |
| --- | --- | --- |
| 1 | 3,4 s | 3,1 s |
| 20 | 11,7 s | 3,0 s |

Son de antes de medir el error; los de ahora están en la sección 6.

Un paso directo cuesta unos 4 ms; el de FNA no se distingue del ruido. Lo demás es leer y escribir el modelo entero en cada instante, igual en los dos. FNA compensa con muchos pasos por instante.

## 6. Error medido y aviso

El motor repite la integración con más vectores y compara. Una pasada de comparación no lee las barras del modelo para quien llama, que es casi todo el coste.

- Los vectores de una pasada son los de la anterior y la mitad más, al menos 16. Las bases están anidadas, así que la diferencia de dos respuestas es `Φ(q₂ − q₁)`, sin guardar el movimiento completo.
- `ritz_error` es el mayor cambio en el tiempo: desplazamiento de cualquier masa entre el mayor de todas, y de cada nudo pedido entre el suyo; aceleración absoluta, igual; cortante en la base según X e Y entre el mayor de los dos, y según Z entre el mayor de los tres. Un nudo que se mueve menos del 1 % del máximo se compara con ese 1 %.
- La aceleración solo cuenta según los ejes con masa. Sin masa, la regla de integración da una aceleración que cambia de signo en cada paso, también en la integración directa.
- Dos pasadas pueden coincidir porque a las dos les falta la misma forma: en 15 pisos con un seno de 12 Hz, el cortante de 18 y el de 20 vectores difieren un 17 % y a los dos les falta el 98 %. Por eso la última pasada debe cumplir además las ecuaciones completas, con `ritz_residual` hasta 2e-3. Si no, se añaden más.
- Con `ritz_vectors`, el resultado es el de ese número de vectores, sin cambio, y el error es contra la última pasada. Esta vale como referencia si su propio cambio no pasa del 2 % o de la décima parte del error. Con `ritz_tolerance`, el resultado es el de la última pasada y el error es su cambio respecto a la anterior, que suele ser mucho mayor que el error que queda.
- Se acaba al tener todas las formas, donde es la integración directa y el error es cero salvo la tolerancia de Newton (en 5 pisos, 1,4e-4 en aceleración con `tolerance` 1e-6 y 1,4e-7 con 1e-8), o al pasar de 400 vectores. En ese caso `settled` es falso y hay aviso.

`API-W-RITZ-VECTORS` sale si el error pasa del 5 %, o de `ritz_tolerance`, o si `settled` es falso. `ritz_residual` se sigue dando, pero ya no decide.

### Contra la integración directa

36 edificios y 180 cálculos con `ritz_vectors`, de 300 instantes. El error real se mide en el nudo maestro del techo y en los dos nudos extremos de cada piso. La primera fila usa solo las cuatro medidas con que se eligió el umbral de `ritz_residual`: techo, un nudo de la base, cortante y aceleración del techo, en X e Y. «Antes» es el aviso por `ritz_residual`; «ahora», por `ritz_error`.

| Edificios | Número | Cálculos | Error > 5 % | Antes: no detectados | Antes: de más | Ahora: no detectados | Ahora: de más |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Los 21 de antes, con las cuatro medidas de entonces | 21 | 124 | 64 | 1 | 9 | 0 | 28 |
| Los 21 de antes, planta 4 × 3 | 21 | 124 | 92 | 20 | 0 | 0 | 0 |
| Planta 4 × 3, otros | 2 | 7 | 3 | 1 | 0 | 0 | 0 |
| Planta en L | 7 | 26 | 17 | 4 | 0 | 0 | 0 |
| Planta de 8 × 1 vanos desiguales, masa excéntrica | 6 | 23 | 16 | 3 | 0 | 0 | 0 |
| Todos | 36 | 180 | 128 | 28 | 0 | 0 | 0 |

El error estimado va de 0,98 a 2,63 veces el real cuando este pasa de 2e-3.

Los avisos de más de la primera fila no lo son con la medida completa: en esos cálculos algún nudo extremo de un piso tiene más del 5 %, y las cuatro medidas de entonces no lo miraban. Por eso la segunda fila, con los mismos cálculos, no tiene ninguno y enseña los que `ritz_residual` dejaba pasar.

Con `ritz_tolerance`, en los mismos edificios:

| `ritz_tolerance` | Cálculos | Mayor error real | Vectores | Avisos |
| --- | --- | --- | --- | --- |
| 0,05 | 36 | 1,4e-2 | 15 a 519 | 1 |
| 0,02 | 36 | 1,4e-2 | 15 a 519 | 1 |
| 0,01 | 36 | 1,4e-2 | 15 a 519 | 2 |

### Corrección estática

Sumar `e = K⁻¹r'` a la respuesta se probó y no se usa. El error en desplazamientos baja muy poco (de 1,36e-2 a 1,35e-2 en 5 pisos con 74 vectores) y con una forma que resuena sube (de 1,2 a 1,6 veces el máximo). El de las aceleraciones, con la segunda diferencia de `e` en el tiempo, sube de 0,39 a 0,42 en el primer caso y de 1,2 a 1,9 en el segundo. Lo que falta no se mueve de forma estática.

### Coste

Con más vectores que grados tienen los elementos no lineales, la matriz de cada iteración es la de la rigidez después de la gravedad más un cambio de rango pequeño: `A₀ + RᵀDR`. Se guarda el factor de `A₀` y solo se resuelve `(I + D·R A₀⁻¹Rᵀ) t = D·R A₀⁻¹b`, cuyo tamaño no crece con los vectores. Los modos que ya se conocen se reutilizan. En una estructura con más de 300 grados con masa, los modos se buscan una sola vez, que es lo más lento, y las pasadas siguientes completan con `K⁻¹M` por los vectores: en 10 pisos sin piso rígido y con masa vertical, 660 grados con masa, `ritz_tolerance` baja de 53 a 15 s. Aun así la directa tarda 7 s.

Tiempo de procesador, el menor de tres:

| Edificio, instantes × pasos | Directa | `ritz_vectors` | FNA antes | FNA ahora, con su error | `ritz_tolerance` 0,02 |
| --- | --- | --- | --- | --- | --- |
| 15 pisos, 300 × 1 | 8,2 s | 90 | 6,7 s | 7,5 s | 8,1 s |
| 15 pisos, 100 × 20 | 12,4 s | 90 | 3,7 s | 5,6 s | 5,9 s |
| 15 pisos, 300 × 20 | 28,2 s | 90 | 9,1 s | 13,7 s | 14,8 s |
| 5 pisos sin piso rígido, 100 × 20 | 4,4 s | 180 | 4,2 s | 11,9 s | 12,8 s |

## 7. Límites

- La fricción no cambia con la velocidad, la presión ni la temperatura, y el plomo no se calienta. Conviene repetir el análisis con los valores altos y bajos de cada propiedad.
- La goma no se endurece con deformaciones grandes, ni pierde rigidez vertical al desplazarse.
- Los aisladores solo entran en `nonlinearStatic`, `pushover` y `timeHistory` con `nonlinear`. En los demás análisis se rechazan y el mensaje pide resortes con su rigidez efectiva.
- El amortiguamiento de Rayleigh con `stiffness` y el de los modos usan la rigidez inicial del aislador, que es alta: añaden un amortiguamiento que no existe. El proporcional a la masa también frena el edificio respecto al suelo.
- En FNA solo pueden ser no lineales los aisladores, los resortes y los amortiguadores. Fibras, rótulas, láminas `reinforced`, suelo que se levanta y `second_order` se rechazan: sus formas cambian con el daño y pocos vectores no las tienen. El momento del peso sobre el aislador sí cuenta.
- `ritz_error` es una estimación, no una cota, y no mira las fuerzas de cada barra. Un pico entre dos instantes leídos no se ve. Con `settled` falso, el error puede ser mayor.
- El error es el de usar pocos vectores. El del paso de tiempo es aparte, y se conoce repitiendo con más `substeps`.
- Sin pisos rígidos hacen falta cientos de vectores, y la integración directa suele costar menos.
- Leer todo el modelo en cada instante sí depende del tamaño.
