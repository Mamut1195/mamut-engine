# Bitácora de sala limpia · ENG-ANL-017

- Ticket / PR: MAM-1055, sismo no lineal en el tiempo por integración directa. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: `NonlinearHistory` en `engine-analysis`; `nonlinear` de `timeHistory` en `engine-input/1`; `iterations` y `stopped` de `time_history` en `results/1`; aviso `API-W-HISTORY-STOPPED`.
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

- Rayleigh usa la rigidez en reposo, antes de la gravedad. Lo que fluye conserva el amortiguamiento de cuando era elástico, que puede sumar una fuerza que ya no resiste. Por eso la guía recomienda el de los modos o el proporcional a la masa.
- Modal: `D = Σ 2ζω (Mφ)(φᵀM v)`. Es una matriz llena, así que va en las fuerzas pero no en la tangente. Lo que falta en la tangente lo corrige la sección 3.
- Amortiguador `F = c·|v|^e·signo(v)`. Con `e < 1` la pendiente es infinita en `v = 0`; por debajo de 0,1 mm/s es la recta que llega a ese punto.

## 3. Iteraciones

La tangente es simétrica y no lleva parte del efecto del axil en las rótulas, ni el amortiguamiento modal: sola, el error baja en una proporción fija, de 0,4 por iteración en el ejemplo. La mezcla de Anderson lo remedia. De las cuatro últimas iteraciones se sabe cuánto cambió el desequilibrio `Δr` con cada movimiento `Δx` y qué corrección `Δd` daba la tangente. La corrección es `d − Σ gᵢ(Δdᵢ + Δxᵢ)`, con `g` de mínimos cuadrados en trabajo, `Δdᵢᵀ Δrⱼ`, que no mezcla unidades de fuerza y de momento. Solo cambia el camino: la solución la decide la misma tolerancia. El ejemplo `nonlinear-history` pide 7,3 iteraciones por paso de media, y un edificio de 255 barras con rótulas, 3,7.

Una corrección que se pasa, porque el desequilibrio se le opone más de lo que la empujaba, se acorta hasta cuatro veces. Un paso que en cinco iteraciones no mejora se divide sin esperar a `max_iterations`, salvo en la última división. Los siguientes siguen cortos hasta que uno converge en cuatro iteraciones o menos; con elementos que se ablandan, en doce, porque un paso entero que abre fisuras rara vez pide menos de ocho. Si un elemento no tiene respuesta en el punto de prueba, la corrección se acorta a la mitad, y el paso se divide solo si no basta. Con diez divisiones sin equilibrio la respuesta acaba y dice por qué.

## 4. Energía

`½vᵀMv + ΣΔuᵀ(P+P')/2 + ΣΔuᵀ(D+D')/2 = ΣΔuᵀ(F+F')/2`. Con aceleración media la igualdad es exacta para cualquier `P`; con HHT la diferencia es lo que disipa la regla. El trabajo de los elementos no separa lo recuperable de lo gastado.

## 5. Comprobaciones

- Mientras nada fluye, igual a `DirectHistory` con HHT y Newmark, a 1e-8; y un edificio excéntrico de dos pisos con amortiguadores, igual a `timeHistory` con `direct`, a 1e-6 en desplazamientos, esfuerzos, derivas y extremos.
- Oscilador bilineal contra un Runge-Kutta propio con los cambios de rama localizados: error de 4,7e-5 con pasos de 4 ms y 2,1e-6 con 1 ms, sobre 25 mm. Al dividir el paso entre 4 el error baja 22 veces, más que el orden dos.
- Velocidad límite de un amortiguador con potencia bajo una fuerza constante, `(F/c)^(1/e)`. Amortiguamiento modal igual al proporcional a la masa cuando deben coincidir.
- Piso con rótulas en sus cuatro columnas: el cortante no pasa de `Σ2M/h` más 1e-7, y llega a más del 97 %. Balance de energía a 1e-6. En sentido contrario, la imagen a 3e-3 de la resistencia, por los momentos de la gravedad.
- Fuerzas del amortiguador en SI y en kip-in, iguales a `c·v^e`.

### Un muro llevado a su resistencia

Muro de 3 × 6 m en láminas `reinforced`, 1500 kN, una masa de 150 t y un seno de 6 m/s², 400 instantes de 10 ms. Antes, una prueba en la que los modos internos de una lámina no se equilibraban partía el paso, y los siguientes casi nunca volvían al entero: en 200 instantes hacía 546 pasos, y ahora 201. La rigidez sin ablandamiento parte además de los modos internos que la respuesta ya había hallado, en vez de buscarlos otra vez, y sus productos no recorren los bloques que son cero.

| Elementos | Antes: iteraciones, CPU | Ahora |
| --- | --- | --- |
| 3 × 6 | 8578, 34,5 s | 4216, 16,5 s |
| 6 × 12 | 13 223, 186,8 s | 7129, 102,6 s |

Los tiempos se midieron uno tras otro con la máquina ocupada; sirve su relación.

Cortante máximo del de 3 × 6 al dividir el paso, en kN:

| Pasos por instante | 1 | 2 | 4 | 8 | 16 |
| --- | --- | --- | --- | --- | --- |
| Antes | 959,2 | 961,7 | 966,1 | 975,1 | 976,8 |
| Ahora | 964,3 | 968,4 | 969,5 | 975,0 | 978,0 |

Converge, así que la diferencia que quedaba es el error del paso de tiempo: un 1,4 % con 10 ms. En un instante cualquiera el error es mayor: a 1 s salen 664 kN con hasta 4 pasos y 774 con 8 y 16, antes y ahora.

## 6. Límites

- El equilibrio de cada paso no dice que el paso sea bastante corto: hay que repetir con más `substeps`.
- Sin desplazamientos impuestos en los apoyos, estado inicial distinto de la gravedad, ni temperatura.
- Un nudo cuyas barras fluyen todas a la vez no tiene rigidez al giro. El paso se divide; si aun así no hay equilibrio, la respuesta acaba y lo dice.
