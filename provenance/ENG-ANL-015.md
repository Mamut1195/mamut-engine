# Bitácora de sala limpia · ENG-ANL-015

- Ticket / PR: MAM-1055, viento dinámico, vibraciones y máquinas. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: módulo `dynamics` de `engine-analysis`, con `superposition` y `oscillator`, extraídos de `time_history`, y su conexión con JSON, TOML, Rust y Python (sección 9).
- Fuentes permitidas usadas: las de la tabla.
- Derivaciones propias: las de las secciones 2 a 6.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, por métodos independientes y con una serie publicada, en `crates/engine-analysis/tests/dynamics/` y `crates/engine-api/tests/vibration.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

| Fuente | Qué se tomó |
| --- | --- |
| JCSS, *Probabilistic Model Code*, viento, <https://jcss-pmc.github.io/PMC/part-02/wind.html>, leído por extractos | Factor de pico (ecs. 17.33 a 17.36) y coherencia exponencial (17.28 a 17.32). |
| MathWorks, *Rainflow counts for fatigue analysis*, <https://it.mathworks.com/help/signal/ref/rainflow.html>, leída completa | Regla de tres puntos y las dos series de la prueba, con su conteo. |
| DIANA, manual de teoría, <https://manuals.dianafea.com/d100/Theory/node167.html>, solo un extracto de un buscador | β, γ e intervalo de α en HHT. |
| Holmes, *Wind Loading of Structures*, solo un extracto de un buscador | Atribución del factor de pico a Davenport. |

El buscador mostró también páginas del manual de usuario de OpenSees sobre HHT. No se abrió su código.

No se leyeron ASTM E1049 ni los artículos originales de Davenport, Newmark, y Hilber, Hughes y Taylor. Duhamel, Rayleigh, Newmark, la varianza con ruido blanco, la serie de la fuerza móvil, Miner y la dosis de vibración son conocimiento general: se comprobaron como dice la sección 7.

## 1. Problema

El motor solo aceptaba aceleraciones del suelo en el tiempo, por modos y con un amortiguamiento. Faltaban las fuerzas en el tiempo, la integración directa, las máquinas, la vibración aleatoria, las cargas móviles, las pisadas, los espectros de un registro y la fatiga.

## 2. Una sola recuperación

Toda respuesta es una suma de estados estáticos `K u = f`, cada uno con su coeficiente en el tiempo, la frecuencia o la posición. Los esfuerzos se recuperan una vez por estado. Las cargas de los casos entran con su estado completo, así que las barras cargadas conservan sus esfuerzos de empotramiento.

`superposition` y `oscillator` salen de `time_history` sin cambiar sus resultados: un resumen de los bits de extremos, pasos, cortantes y aceleraciones es igual antes y después. Al buscar extremos no se repiten las filas nulas ni las iguales a las de la sección anterior.

Dos mensajes de error cambian su comienzo de `Time history:` a `Superposition:`: paso inexistente, y nudo o barra inexistente. El código del error es el mismo.

## 3. En el tiempo

**Por modos.** Cada función es recta entre sus puntos. El tiempo se corta también en ellos, y cada tramo se integra en forma cerrada para cualquier ζ ≥ 0:

```text
u = Σ s_k(t) K⁻¹F_k + Σ (φ_j/ω_j²)·(ω_j² q_j − φ_jᵀF(t))
```

La primera suma incluye la corrección estática de los modos no calculados. Se informa de qué parte de la energía inicial representan los modos.

**Directa.** Newmark y HHT-α sobre las matrices dispersas, con una factorización de `M + (1+α)(γhC + βh²K)`. Un Newmark que no es estable con cualquier paso es un error. Los desplazamientos se guardan como sumas de una base ortonormal en energía, con 1e-10 de la norma mayor como tolerancia. Se devuelven el balance de energía y la fuerza de cada amortiguador. Las componentes sin masa parten en equilibrio con la carga.

## 4. Armónico

Por modos, `q = φᵀP/[ω_j²(1 + iη) − ω² + 2iζωω_j]`. En directo, `[K(1 + iη) + iH + iωC − ω²M]U = P`, con una factorización de K para todo el barrido: U se busca en una base de Krylov común, que crece con `K⁻¹` del residuo hasta 1e-10 de la carga en norma de energía. La parte estática se resta con sus cargas reales antes de reducir la base; reducirla con cargas unitarias perdía precisión cuando un caso va multiplicado por un factor grande.

## 5. Aleatoria y viento

Las densidades son de un solo lado y por Hz. Se calcula una matriz de covarianzas de modos y fuentes, con todos los términos cruzados, y cada respuesta es una forma cuadrática. La integral usa Gauss de 8 puntos con paneles proporcionales a la distancia al polo más próximo. Se rechazan las densidades que dan varianza negativa a una suma de fuentes.

La frecuencia media sale de la varianza de la derivada, y el pico de `g = √(2 ln νT) + 0,5772/√(2 ln νT)`. Por debajo de 1,33 ciclos se mantiene su mínimo. Una ráfaga cambia la fuerza media en `2Fu/U`. El espectro, la velocidad y la coherencia los da quien llama.

## 6. Cargas móviles, pisadas y registros

- Móviles: una fuerza unitaria en muchas posiciones da las líneas de influencia. El tren reparte cada fuerza entre dos posiciones; en dinámico, cada posición es un caso con su función del tiempo. Los modos y las líneas de influencia se resuelven una vez para todos los trenes. La envolvente estática incluye la línea vacía, cuando el tren ya ha salido.
- Pisadas: suma de armónicos dados por quien llama. Régimen permanente, y arranque desde el reposo como permanente más vibración libre. El impulso por paso también lo da quien llama: actúa donde el peso y en su dirección, dividido por la resultante del caso, así que no depende de su tamaño.
- Espectro de un registro: oscilador exacto, picos con un cúbico entre puntos y un ciclo libre al final. El de piso es el de la aceleración absoluta de un nudo.
- Fatiga: rainflow con ciclos y medios ciclos. La curva S-N es de quien llama.

## 7. Comprobaciones

| Prueba | Contra qué | Tolerancia |
| --- | --- | --- |
| Fuerzas con saltos, retraso y puntos fuera de los pasos; ζ de 0, 0,05, 1 y 1,7 | Integral de Duhamel por Simpson | 1e-10 de la estática |
| Masa soltada | Decremento logarítmico | 1e-10 |
| Movimiento del suelo | `time_history` | 1e-12 m/s² |
| Newmark y HHT con 100, 200 y 400 subpasos | Solución modal exacta con todos los modos | orden entre 1,9 y 2,1 |
| Balance de energía con amortiguador, aceleración media | Energía inicial más trabajo | 1e-9 |
| Rotor sobre apoyo amortiguado, viscoso e histéresis | Fórmula cerrada | 1e-13 m |
| Amortiguamiento localizado, 60 frecuencias | Sistema denso de partes real e imaginaria | 1e-10 |
| Armónico por modos y directo | Uno contra otro, en esfuerzos de hasta 1e4 N | 1e-4 N |
| Armónico por modos, con dos casos desfasados | Historia larga en el tiempo | 1e-4 de 40 kN |
| Ruido blanco, ζ de 0,002, 0,05 y 0,9 | `S/(8ζω³m²)` | 1e-7 |
| Fuentes correlacionadas con modos próximos | Suma de trapecios de la respuesta armónica | 1e-6 |
| Ráfagas sobre mástil rígido, con y sin coherencia | Integral a mano | 1e-6 |
| Líneas de influencia de una viga | Triángulos exactos | 1e-9 |
| Tren de tres ejes | Búsqueda cada milímetro | 1e-6 |
| Fuerza que cruza una viga, y vibración posterior | Serie de 59 términos | 1e-3 de la flecha estática |
| Pisadas en resonancia | `F/(2ζm)` | 1e-12 |
| Pisadas desde el reposo y permanentes | Historia en el tiempo | 3e-3 |
| Registro constante y resonancia sin amortiguar | Fórmulas cerradas | 1e-5 y 1e-3 |
| Rainflow | Las dos series publicadas | exacto |

Una exploración que no se queda, con diafragma rígido, amortiguadores, caso y suelo a la vez, dio potencia aportada igual a la disipada a 3e-16 y balance de energía a 1e-14.

Tiempos en modo optimizado con 9882 grados de libertad y 17 213 barras, en una máquina compartida y cargada, así que son orientativos:

| Análisis | Solución | Recuperar | Extremos |
| --- | --- | --- | --- |
| Historia modal, 30 modos y 2000 pasos | 9,9 s | 2,7 s | 3,5 s |
| Integración directa, 2000 pasos | 61,6 s | 15,9 s | 11,2 s |
| Armónico por modos, 200 frecuencias | 12,4 s | no medido | no medido |
| Armónico directo, 200 frecuencias hasta 10 Hz | 38,9 s | 10,6 s con la envolvente | incluidos |
| Aleatoria, 30 modos | 9,5 s | 3,3 s con los picos | incluidos |
| Tren de 20 ejes, dinámico | 10,1 s | 9,4 s con los extremos | incluidos |
| Pisadas, 20 ritmos y un nudo | 13,3 s | no aplica | no aplica |

En los análisis por modos casi todo es el cálculo de los modos. El tren estático completo, con sus líneas de influencia, tarda 1,4 s.

## 8. Límites

- Todo es lineal, y los apoyos no se mueven entre sí.
- Las fuerzas de barras y apoyos son elásticas. Se dan aparte las de los amortiguadores localizados; no las del resto del amortiguamiento.
- Con componentes sin masa, `C = βK` retrasa también su parte estática, y la integración directa no coincide con la modal. Es una propiedad de ese amortiguamiento.
- La carga de la integración directa se lee en los puntos de sus pasos: un salto entre dos se ve en el siguiente.
- El armónico directo parte de K: muy por encima de los primeros modos necesita muchos vectores, y a partir de 1500 da error. Necesita una rigidez definida positiva.
- La vibración aleatoria es estacionaria, gaussiana y por modos, con co-espectros reales: sin desfase entre fuentes. El viento es casi estático en su dirección, sin desprendimiento de remolinos ni amortiguamiento aerodinámico.
- El factor de pico es para muchos ciclos, y da de más con banda estrecha.
- Las cargas móviles no llevan masa ni suspensión del vehículo, porque la matriz de masa cambiaría en cada paso.
- Miner no cuenta el orden de los ciclos ni la tensión media.

## 9. Conexión con los formatos de entrada

- `timeHistory` se amplía. Un documento sin campos nuevos sigue el camino de antes; con alguno, usa `dynamics`. Métodos nuevos, todos `Experimental`: `harmonic`, `randomVibration`, `movingLoads` y `footfall`. Los datos y su validación están en `engine-api/src/vibration/`, y el cálculo, en `run/vibration/`.
- El estado de cada caso se resuelve con factor 1 y se lee en las mismas secciones que `static_loads`. En las cargas móviles, el estado constante se lee además en las posiciones de la fuerza.
- Los casos `peakN` dan los valores del instante con mayor fuerza sobre el suelo según cada acelerograma y cada eje global con fuerza; `oppositeN`, en el armónico, medio ciclo después.
- `concrete_design` y `foundations` solo aceptan casos cuyos valores actúan juntos. La vibración aleatoria no tiene ninguno, y las pisadas no dan casos.
- En las ráfagas, el caso de cada punto es su viento medio, y entra una vez en los resultados. Repetirlo en `static_loads` es un error.
- Los espectros de un registro, el confort y la fatiga no necesitan modelo: en Python son `mamut_engine.vibration`.

La integración directa proyecta sus desplazamientos sobre la base de ocho en ocho, y solo repite la pasada con un vector nuevo: la proyección era más de la mitad del tiempo y ahora es menos de la cuarta parte. Lo que más cuesta es ya la sustitución triangular de cada paso.

Documentos completos por el CLI en modo optimizado, con 10 044 grados de libertad, 4557 barras y 30 modos. Máquina compartida y cargada: el tiempo de CPU es más fiable que el transcurrido, y los dos son orientativos.

| Documento | CPU | Transcurrido | Memoria |
| --- | --- | --- | --- |
| `timeHistory`, dos fuerzas y 2000 pasos | 12 s | 39 s | 0,7 GB |
| `timeHistory` directo, 2000 pasos y un amortiguador | 128 s | 247 s | 1,6 GB |
| `harmonic`, 200 frecuencias | 7 s | 18 s | 0,9 GB |
| `randomVibration`, ráfagas en 31 pisos | 8 s | 13 s | 0,7 GB |
| `movingLoads`, 20 ejes, un cruce estático y tres dinámicos, 16 casos | 32 s | 58 s | 3,4 GB |
| `footfall`, 20 ritmos, 4 armónicos y dos nudos | 2 s | 4 s | 0,2 GB |

Las pruebas de `engine-api/tests/vibration.rs` comparan con soluciones cerradas, en SI y en kN-m: un oscilador con fuerza súbita y suelta, con amortiguador, en régimen permanente, con ruido blanco sobre un caso y sobre el suelo, con ráfagas y con pisadas; y una viga con una masa central, con un tren estático y con un cruce tan rápido que es un golpe, `v₀ = 5FL/(8vm)`.

## 10. Espectro de un registro por el contrato (fase E)

`recordSpectrum` publica `dynamics::response_spectrum` de la sección 6 sin cambiarla: varios registros, con su factor, por varios amortiguamientos y periodos. No necesita estructura. El trabajo es proporcional a `puntos × 40 Δt/T` y se limita antes de empezar.

`crates/engine-api/tests/record_spectrum.rs` lo compara con una aceleración `a` que empieza de golpe y se queda: `u = a/ω² (1 − cos ωt)`, así que la pseudoaceleración es `a (1 + e^{−πζ/√(1−ζ²)})`, a 1e-5, con amortiguamiento 0 y 0,05; un periodo de 0 da la del suelo.
