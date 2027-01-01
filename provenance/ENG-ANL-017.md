# Bitácora de sala limpia · ENG-ANL-017

- Ticket / PR: MAM-1055, sismo no lineal en el tiempo por integración directa. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: `NonlinearHistory` en `engine-analysis`; `nonlinear` de `timeHistory` en `engine-input/1`; `iterations` y `stopped` de `time_history` en `results/1`; aviso `API-W-HISTORY-STOPPED`. Desde 2027-01-01, `histories`, `energy_groups` y `rotation_limit` de `nonlinear`, y `histories`, `energy_groups` y `hinge_energy` de sus resultados.
- Fuentes permitidas usadas: el código y las bitácoras de este repositorio. No se abrió ningún libro, artículo ni página externa. Las fórmulas de Newmark y HHT son las de `ENG-ANL-015`; la mezcla de Anderson es conocimiento general.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: en `crates/engine-analysis/tests/dynamics/nonlinear.rs` y `crates/engine-api/tests/nonlinear_history.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Ecuaciones

Con `P(u)` las fuerzas de los elementos desde su última historia aceptada, `D(v)` las del amortiguamiento y `F` las cargas, cada paso cumple

`M a' + (1+α)[D(v') + P(u') − F'] − α[D(v) + P(u) − F] = 0`,

con `u'` y `v'` de Newmark. Con `α = 0` es Newmark. La incógnita es `a'`. La tangente, dividida entre `1+α`, es `K + γ/(βh)·C + M/(βh²(1+α))`. Tiene el patrón de la rigidez más el de los amortiguadores, y se factoriza de nuevo solo si cambia algún elemento, la pendiente de un amortiguador o el paso.

La historia de los elementos se acepta solo con equilibrio, así que un paso fallido no deja huella. La gravedad entra antes, con las mismas reglas que en `pushover`, y no se mueve.

## 2. Amortiguamiento

- Rayleigh usa la rigidez en reposo, antes de la gravedad. Lo que fluye conserva el amortiguamiento de cuando era elástico, que puede sumar una fuerza que ya no resiste. Por eso la guía recomienda el de los modos, el proporcional a la masa o `elastic_part`, que no cuenta el giro plástico de las rótulas ([ENG-ELM-017](ENG-ELM-017.md), sección 5).
- Modal: `D = Σ 2ζω (Mφ)(φᵀM v)`. Es una matriz llena, así que va en las fuerzas pero no en la tangente. Lo que falta en la tangente lo corrige la sección 3. Con `damping_state = after_static_loads` los modos son los de `K φ = ω² M φ` con `K` la tangente de cada elemento en el equilibrio con `static_loads`, desde su historia: con P-Delta, contactos y péndulos. La masa es la misma.
- Amortiguador `F = c·|v|^e·signo(v)`. Con `e < 1` la pendiente es infinita en `v = 0`; por debajo de 0,1 mm/s es la recta que llega a ese punto.
- Amortiguador de giro: la misma expresión con los giros de sus nudos alrededor de `direction`; da un momento.

## 3. Iteraciones

La tangente es simétrica y no lleva parte del efecto del axil en las rótulas, ni el amortiguamiento modal: sola, el error baja en una proporción fija, de 0,4 por iteración en el ejemplo. La mezcla de Anderson lo remedia. De las cuatro últimas iteraciones se sabe cuánto cambió el desequilibrio `Δr` con cada movimiento `Δx` y qué corrección `Δd` daba la tangente. La corrección es `d − Σ gᵢ(Δdᵢ + Δxᵢ)`, con `g` de mínimos cuadrados en trabajo, `Δdᵢᵀ Δrⱼ`, que no mezcla unidades de fuerza y de momento. Solo cambia el camino: la solución la decide la misma tolerancia. El ejemplo `nonlinear-history` pide 7,3 iteraciones por paso de media, y un edificio de 255 barras con rótulas, 3,7.

Una corrección que se pasa, porque el desequilibrio se le opone más de lo que la empujaba, se acorta hasta cuatro veces. Un paso que en cinco iteraciones no mejora se divide sin esperar a `max_iterations`, salvo en la última división. Los siguientes siguen cortos hasta que uno converge en cuatro iteraciones o menos; con elementos que se ablandan, en doce, porque un paso entero que abre fisuras rara vez pide menos de ocho. Si un elemento no tiene respuesta en el punto de prueba, la corrección se acorta a la mitad, y el paso se divide solo si no basta. Con diez divisiones sin equilibrio la respuesta acaba y dice por qué.

## 4. Energía

`½vᵀMv + ΣΔuᵀ(P+P')/2 + ΣΔuᵀ(D+D')/2 = ΣΔuᵀ(F+F')/2`. Con aceleración media la igualdad es exacta para cualquier `P`; con HHT la diferencia es lo que disipa la regla. El trabajo de los elementos no separa lo recuperable de lo gastado.

### De un grupo de partes

`P` es la suma de las fuerzas de los elementos, así que `ΣΔuᵀ(P+P')/2` es la suma de `ΣΔuₑᵀ(fₑ+fₑ')/2`, y cada grupo tiene sus sumandos en los mismos pasos, también los partidos.

- Elemento que puede fluir: `fₑ` es la de la última iteración, que ya estaba calculada.
- Elemento lineal: `fₑ = K uₑ` con `K` simétrica, y `(u'−u)ᵀK(u+u')/2 = ½u'ᵀKu' − ½uᵀKu`. La suma se cancela término a término, así que basta leer `½uᵀKu` en cada instante y restar la de t = 0.
- Amortiguado: `ΣΔuᵀ(D+D')/2` con `D` de los amortiguadores del grupo y de la parte de `part_damping` en sus elementos. `rayleigh` y los modos son de toda la estructura y quedan fuera de los grupos.

Con vectores de Ritz valen las mismas sumas: `uₑ = u₀ + Φq`, y la matriz de cada grupo se proyecta como la total.

### De las rótulas

`Σ ½(M+M')·Δθp` en los dos ejes y en cada paso aceptado. En una barra elástica de primer orden, sin cargas de tramo que cambien, sus giros son `θ = F M + θp` con `F` simétrica. Entonces `½(M+M')ᵀΔθ = ½M'ᵀFM' − ½MᵀFM + ½(M+M')ᵀΔθp`: la parte recuperable y este término, exactos. Por eso `strain − hinge_energy` no acumula error. Con segundo orden o con cargas de tramo que cambian es aproximado, y la diferencia baja al dividir el paso.

En el paso en que empieza a girar, el momento que cuenta es la media de los de sus extremos y no la resistencia: de 45 a 60 kN·m con 0,002 rad son 105 J, no 120.

### Giro que detiene

Con `e` la dirección entre dos nudos a distancia `L` y `Δu` su movimiento relativo, la línea gira `|Δu − (Δu·e)e|/L`; un nudo, la norma de su giro. `rotation_limit` mira los nudos, las barras y los lados de las láminas; es la medida de `API-W-LARGE-ROTATION` (`ENG-ANL-019`). No mira resortes ni aisladores, cuya longitud no dice nada de un giro. Cuenta desde la forma sin deformar, con la gravedad. La respuesta acaba en el último instante que cumple, para que todo lo escrito valga, también los extremos; si la gravedad sola lo pasa, es un error. Entre dos instantes no se mira.

## 5. Comprobaciones

- Mientras nada fluye, igual a `DirectHistory` con HHT y Newmark, a 1e-8; y un edificio excéntrico de dos pisos con amortiguadores, igual a `timeHistory` con `direct`, a 1e-6 en desplazamientos, esfuerzos, derivas y extremos.
- Oscilador bilineal contra un Runge-Kutta propio con los cambios de rama localizados: error de 4,7e-5 con pasos de 4 ms y 2,1e-6 con 1 ms, sobre 25 mm. Al dividir el paso entre 4 el error baja 22 veces, más que el orden dos.
- Velocidad límite de un amortiguador con potencia bajo una fuerza constante, `(F/c)^(1/e)`. Amortiguamiento modal igual al proporcional a la masa cuando deben coincidir.
- Piso con rótulas en sus cuatro columnas: el cortante no pasa de `Σ2M/h` más 1e-7, y llega a más del 97 %. Balance de energía a 1e-6. En sentido contrario, la imagen a 3e-3 de la resistencia, por los momentos de la gravedad.
- Fuerzas del amortiguador en SI y en kip-in, iguales a `c·v^e`.

- Estados en el tiempo: iguales a los de `maximum`, `minimum` y el caso del pico, y los de `every` 7 a los mismos instantes de `every` 1.
- Resorte que fluye, 10 MN/m y 50 kN, llevado a 20 mm sin volver: `50·(20 − 2,5) = 875 J` al acortar el paso, y con cualquier paso los trapecios de sus dos ramas.
- Resorte lineal de 2 MN/m con amortiguamiento crítico y 24 kN de golpe: acaba en 12 mm, con 144 J en el resorte, 144 J en el amortiguador y 288 J de entrada. Con el mismo amortiguamiento en `part_damping`, c/k, da lo mismo.
- Rótula de 60 kN·m: 0,02 rad dan 1200 J; el paso de 45 a 60 kN·m con 0,002 rad, 105 J; y una curva que baja a 0,75 en 0,02 rad, 1050 J. En los dos ejes y sentidos.
- La suma de los grupos es el total, a 1e-9 de su mayor valor: cadena con pasos enteros, divididos, partidos y con vectores; piso con rótulas, muro, un apoyo que se levanta, dos amortiguadores y un `part_damping` de dos grupos; y edificio sobre tres tipos de aisladores.
- Línea de (0, 0, 0) a (3, 0, 4) m cuyo extremo se mueve (0,3; 0,2; 0,1) m: gira `√(0,14 − 0,26²)/5 = 0,05381 rad`. Con ese límite más o menos una millonésima, sigue o se rechaza, como barra y como lado de lámina.
- Columna de 3 m cuya rótula pierde el 95 %: con 0,1 rad acaba antes de 0,3 m, con las mismas filas que sin límite, y la fila siguiente de esa otra respuesta lo pasa.
- **Cuándo empieza a girar** (`first_turn`): mástil de 3 m con 80 kN de golpe; `80(1 − cos ωt) = 100` en `cos ωt = −¼`, 0,1953 s, el paso 391 de 0,5 ms, con un paso de holgura e igual con `every` 1, 7 y 100. Con 40 kN no gira y no está.
- **Modos con la carga puesta**: voladizo con un peso `P` arriba de un tercio de `π²EI/4H²`. Su rigidez lateral es `P/(tan κH/κ − H)`, `κ² = P/EI`: el periodo, a 1e-5, y la vibración libre baja `e^(−2πζ/√(1−ζ²))` por ciclo, a 1e-3. En reposo, `3EI/H³`. En primer orden los dos estados coinciden. `T² = T₀²/(1 − P/Pcr)` es la aproximación habitual de esta fórmula.
- Amortiguador de giro: `c·|ω|^e` en SI y en kip-in, y la misma respuesta que `part_damping` con c/k en su resorte.

### Un muro llevado a su resistencia

Muro de 3 × 6 m en láminas `reinforced`, 1500 kN, una masa de 150 t y un seno de 6 m/s², 400 instantes de 10 ms. Antes, una prueba en la que los modos internos de una lámina no se equilibraban partía el paso, y los siguientes casi nunca volvían al entero: en 200 instantes hacía 546 pasos, y ahora 201. La rigidez sin ablandamiento parte además de los modos internos que la respuesta ya había hallado, en vez de buscarlos otra vez, y sus productos no recorren los bloques que son cero.

| Elementos | Antes: iteraciones, CPU | Ahora |
| --- | --- | --- |
| 3 × 6 | 8578, 33,8 s | 4331, 19,5 s |
| 6 × 12 | 13 223, 180,6 s | 6399, 97,8 s |

Los tiempos son de un binario de prueba sin LTO, uno tras otro; sirve su relación.

Cortante máximo del de 3 × 6 al dividir el paso, en kN:

| Pasos por instante | 1 | 2 | 4 | 8 | 16 |
| --- | --- | --- | --- | --- | --- |
| Antes | 959,2 | 961,7 | 966,1 | 975,1 | 976,8 |
| Ahora | 957,9 | 965,1 | 969,5 | 975,0 | 978,0 |

Converge, así que la diferencia que quedaba es el error del paso de tiempo: un 2 % con 10 ms. En un instante cualquiera el error es mayor: a 1 s salen 664 kN con hasta 4 pasos y 774 con 8 y 16, antes y ahora.

## 6. Límites

- Una rótula entre un nudo y una barra que giran en sentidos opuestos puede girar hasta el doble de `rotation_limit`.
- `work` no separa lo recuperable de lo gastado, salvo en las rótulas.
- El equilibrio de cada paso no dice que el paso sea bastante corto: hay que repetir con más `substeps`.
- Sin desplazamientos impuestos en los apoyos ni estado inicial distinto de la gravedad. La temperatura entra como un caso, en `static_loads` o en `forces`.
- Un nudo cuyas barras fluyen todas a la vez no tiene rigidez al giro. El paso se divide; si aun así no hay equilibrio, la respuesta acaba y lo dice.
