# Bitácora de sala limpia · ENG-ANL-009

- Ticket / PR: MAM-1055, respuesta lineal en el tiempo a acelerogramas. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-23 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: `engine-input/1` gana el método `timeHistory` y `results/1` el bloque opcional `time_history`. Los demás documentos no cambian.
- Fuentes permitidas usadas: el código y las bitácoras de este repositorio, en especial `ENG-ANL-002` y `ENG-ANL-004`. No se abrió ningún libro, artículo ni página externa.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-analysis/tests/time_history.rs` y `crates/engine-api/tests/time_history.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Ecuación y modos

Con desplazamientos relativos al suelo y partiendo del reposo,

`M ü + C u̇ + K u = −M Σ_d r_d a_d(t)`.

`φ_jᵀ M φ_j = 1` y la misma razón de amortiguamiento ζ en todos los modos dejan un oscilador por modo:

`q̈ + 2 ζ ω q̇ + ω² q = −P(t)`, `P = Σ_d Γ_jd a_d`, `Γ_jd = φ_jᵀ M r_d`.

La masa de los apoyos no excita la estructura ni entra en el cortante basal, como en `ENG-ANL-004`.

## 2. Integración exacta de cada paso

El registro es lineal entre puntos: en un paso h, `−P = p₀ + s t`. Una solución particular es `(p₀ + s t)/ω² − 2 ζ s/ω³`. El resto, con valores iniciales x y v, es una vibración libre. Con `ω_d = ω √(1 − ζ²)`, `S = e^(−ζωh) sen(ω_d h)/√(1 − ζ²)` y `C = e^(−ζωh) cos(ω_d h)`:

`x(h) = (C + ζS) x + (S/ω) v`, `v(h) = (C − ζS) v − ω S x`.

No hay amortiguamiento numérico, error de periodo ni límite de estabilidad: el paso puede superar el periodo.

Entre dos puntos, una oscilación de n puntos por periodo puede superar el valor leído en una fracción `1 − cos(π/n)`: 4,9 % con n = 10 y 0,3 % con n = 40. Para los extremos, cada paso se divide hasta que el modo más corto de los pedidos tiene 40 puntos por periodo, con 20 divisiones como máximo. Dividir no aproxima nada: el registro sigue siendo lineal en cada parte y la solución es la misma. Con más de 2²⁵ coeficientes se divide menos.

## 3. Modos omitidos

Los modos que no se piden responden de forma estática:

`u = Σ_j φ_j q_j − Σ_d g_d a_d`, `K g_d = M (r_d − Σ_j Γ_jd φ_j)`.

La respuesta se escribe con patrones `K g = f`: `f_j = M φ_j` con coeficiente `ω_j² q_j`, y el resto de cada dirección con `−a_d`. Todos usan una sola factorización. Las fuerzas son elásticas, `K u`: equilibran la inercia y el amortiguamiento juntos. Sin amortiguamiento el cortante basal es la inercia de toda la masa, con cualquier número de modos.

La parte estática se mueve con el suelo y no añade aceleración relativa: la aceleración absoluta de un nudo es `Σ_j φ_j q̈_j + Σ_d r_d a_d`.

`parts` da las tres partes del desplazamiento de un nudo. Con `D̈ + 2 ζ ω_j Ḋ + ω_j² D = −a_d`, `q_j = Σ_d Γ_jd D_jd`, y

`u = u₀ + Σ_d (Σ_j Γ_jd φ_j D_jd − g_d a_d)`.

`modes` es `Γ_jd φ_j`, que no depende del signo ni de la escala del modo; `rest` es `g_d` y `constant` es `u₀` (sección 4a). La prueba suma las partes con un oscilador calculado aparte, con dos masas, un solo modo, dos acelerogramas y una carga fija.

## 4. Máximos y mínimos

Cada fuerza y desplazamiento es una suma de coeficientes en el tiempo por el valor de cada patrón. Los casos `maximum` y `minimum` guardan los extremos de cada valor en su propio instante, así que sus valores no actúan juntos. Sin cargas en las barras los diagramas son lineales y los extremos están en sus secciones calculadas.

`peak1`, `peak2`… son la respuesta completa en un punto del registro: el de mayor `|V·d|`, con V la fuerza dinámica sobre el suelo y d la dirección de cada acelerograma. Sus valores están en equilibrio con la inercia y el amortiguamiento de ese instante.

## 4a. Cargas estáticas

El problema es lineal: la respuesta a la gravedad y otros casos con factor, `K u₀ = Σ γ F`, se suma a la dinámica en todo instante. Los extremos de la suma son los dinámicos más un valor fijo por sección. En una barra cargada el diagrama estático es curvo y el dinámico lineal, así que la sección de mayor momento cambia con el tiempo; esas barras se leen en 17 secciones además de las críticas del estado estático.

## 4b. Fuerza sobre el suelo

El cortante basal es la suma de las fuerzas `f = K u` en cada dirección, y no la de las reacciones de los apoyos: en equilibrio son iguales, salvo que parte llegue al suelo por resortes o por un suelo elástico. El espectro de respuesta usa la misma suma. Antes omitía esa parte: una viga apoyada solo en suelo elástico daba cortante nulo en lugar de `m Sa`.

El tiempo se divide en bloques de 32 pasos. El máximo y el mínimo de cada coeficiente en un bloque acotan la respuesta en él, y solo se calculan los bloques que pueden mejorar lo encontrado, con un margen por redondeo.

## 5. Comprobaciones

- **Un grado de libertad** contra la integral de Duhamel por cuadratura, con ζ = 0, 0,05 y 0,6 y pasos de 0,03 a 1,6 periodos: 1e-11 relativo a la escala.
- **Aceleración constante** sin amortiguamiento, `u = −a/ω² (1 − cos ωt)`, en los cinco sistemas de unidades.
- **Modos omitidos**: equilibrio con la inercia de toda la masa con 1 a 4 modos, y respuesta estática con un solo modo y un registro lento.
- **Edificio 3D** de tres pisos con muro y masas distintas en cada nudo, con y sin diafragmas, en dos direcciones y 400 pasos. Se comparó con un cálculo aparte: flexibilidad de casos estáticos unitarios y exponencial de matriz por paso. Todas las fuerzas, desplazamientos y aceleraciones coinciden con 2e-10 relativo, con todos los modos, 20, 6 y 1.
- **Cargas estáticas, resortes e historias**: el mismo edificio, con la base sobre resortes, dos resortes entre nudos y dos casos con cargas en barras y losas. Extremos, diagramas, casos `peak`, historias y cortante basal coinciden con 2e-10 relativo, con 54, 20 y 3 modos.
- **Pico entre puntos**: contra seis veces más divisiones, falta como mucho un 0,45 % de la amplitud con todos los modos, el más corto de 0,004 s, y un 0,07 % con tres. Leyendo solo el registro faltaba hasta un 35 % y un 0,7 %.
- **Registro nulo**: los casos son la combinación estática, con temperatura en cerchas y vigas y con la masa tomada de las cargas.
- **Resortes en cada análisis**: puntal articulado sostenido por dos resortes en serie. P-Delta `u = F/(k − P/H)`, pandeo `P = k H`, periodo, espectro y sismo contra sus soluciones cerradas.

Tiempo del CLI con 24 modos y dos registros de 4000 puntos: 2,0 s con 250 nudos, 19 s con 3000 y 141 s con 10 000, con 5,2 GB. La memoria va casi toda al documento de resultados, que tiene cuatro casos: los dos extremos y un pico por registro.

## 6. Límites

Solo respuesta lineal, sin efecto P-Delta. No acepta desplazamientos impuestos, resortes no lineales, combinaciones ni un amortiguamiento distinto por modo.
