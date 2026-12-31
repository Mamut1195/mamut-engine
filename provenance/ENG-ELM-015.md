# Bitácora de sala limpia · ENG-ELM-015

- Ticket / PR: MAM-1055, losas de cimentación y láminas ortótropas y por capas. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: módulos `section` y `soil` y rasgo `ShellElement` de `engine-elements-shell`; módulos `raft` y `vlasov` de `engine-geo`. La conexión con `engine-api`, TOML y Python está en la sección 10.
- Fuentes permitidas usadas: las de la tabla, leídas por extractos.
- Derivaciones propias: las de las secciones 2 a 7.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa; `engine-geo` es dependencia de desarrollo de `engine-elements-shell`, para probar los dos juntos.
- Validación: analítica, en `crates/engine-elements-shell/tests/{section,loads,soil}.rs` y `crates/engine-geo/tests/raft.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

| Fuente | Qué se tomó |
| --- | --- |
| Felippa, triángulos de membrana óptimos (2003), <https://www.scipedia.com/wd/images/d/d3/Draft_Samper_275927944_8115_Pl218.pdf> | β₀ de un material ortótropo. |
| Contenido de calor de polígonos, <https://arxiv.org/html/1902.02606v3> | Integral del ángulo (ec. 1.10), de la que sale la esquina de la sección 5. |
| Modelo de Vlasov, <https://iset.org.in/wp-content/uploads/2024/11/Paper-No.-575.pdf> y <http://journals.pan.pl/Content/83727/mainfile.pdf> | Perfil `ψ(z)`, `k`, `G` y ecuación de γ. |
| Cortante de laminados, <https://cdn.techscience.press/files/sdhm/2006/v2n4/sdhm.2006.002.197.pdf> | Rigidez a cortante por equilibrio de tensiones. |

Son conocimiento general, sin leer la fuente: la función kei, la viga de Hetényi, la lámina bimetálica de Timoshenko, el disco de Boussinesq, la serie de Navier y la torsión de Saint-Venant. Se usan sobre todo como valores esperados.

## 1. Problema

La lámina era homogénea e isótropa, sin temperatura y con carga constante en cada elemento. No había suelo bajo un área. Un solo módulo de balasto no reproduce bordes y centro, porque los muelles no se influyen entre sí.

## 2. Sección

`N = A ε + B κ`, `M = B ε + D κ`, `V = S γ`, respecto al plano de los nudos. La lámina de siempre es un caso con las mismas operaciones y en el mismo orden, así que da los mismos bits.

**Capas.** Las matrices son las integrales de las tensiones planas giradas. Los ángulos múltiplos de 90° se tratan exactos, para que las capas cruzadas no dejen acoplamiento falso.

**Cortante.** El flujo a la altura z es la integral de la pendiente de las tensiones de flexión. `S⁻¹` es la energía de ese flujo: `∫ τᵀ G⁻¹ τ dz`. Una placa homogénea da 5/6, y en madera contralaminada aparece sola la cortante de rodadura. Vale para flexión cilíndrica según cada eje.

**Nervios.** Se reparten en su separación. El nervio aporta `E·b/s` solo en su dirección, su cortante y un cuarto de `GJ/s` a la torsión de la placa, que se reparte entre `Mxy` y `Myx`. La chapa es una lámina delgada con inercia propia. La masa de los cruces se cuenta una vez.

**Triángulo con acoplamiento.** Los modos internos de flexión darían fuerzas de membrana. Se les añade la deformación `−A⁻¹B κ`: así no hay fuerza y resiste solo la flexión respecto al centroide. β₀ usa `ν12·ν21` en vez de ν².

**Masa.** Un centro de masa a la altura z acopla traslación y giro: `u + zθy`, `v − zθx`.

**Franjas que se fisuran.** `Section::softened` invierte la matriz de `[ε, κ]` en los ejes de las franjas, escala la flexibilidad al
tamaño pedido y suma a cada dirección `Δk v vᵀ`, con `v` el trabajo de `M − z N`: añade curvatura alrededor de la altura `z` sin
alargar la lámina ahí. Sumar flexibilidad positiva conserva la matriz definida positiva.

## 3. Temperatura y cargas

La deformación libre `ε₀, κ₀` se resta: cargas nodales `∫Bᵀ D [ε₀, κ₀]`, y al recuperar se quita `D [ε₀, κ₀]`. En capas sale de anular N y M. En un cuadrilátero alabeado, los brazos rígidos se alargan con la deformación media; sin eso, una lámina alabeada y libre tendría tensión.

La carga variable se interpola con las funciones del elemento. En el borde, los lados del triángulo se comban como una viga con 3/2 de sus giros. Para una carga lineal de `a` a `b` los momentos son

```text
 (3/2)·ℓ²·(a/20 + b/30)   y   −(3/2)·ℓ²·(a/30 + b/20)
```

que con `a = b = q` son ±qℓ²/8, el valor de `ENG-ELM-012`. Dos fuerzas opuestas conservan el momento total.

## 4. Suelo bajo el elemento

`K = ∫ k NᵀN + G ∇Nᵀ∇N`, con `k` interpolado. El rozamiento actúa a la distancia `depth` del plano de los nudos.

**Sin tracción.** La zona comprimida se recorta: en el triángulo es un polígono y la integral es exacta. En el cuadrilátero, el campo es lineal en una dirección natural; se corta donde la línea de contacto entra y sale, y se integra a lo largo con 7 puntos. La presión es cero en esa línea, así que la tangente no tiene término por su movimiento y la fuerza es `K u`.

Pasternak sin tracción se rechaza: la superficie del suelo separada de la losa necesita grados de libertad propios.

## 5. Suelo fuera del borde

Fuera, `G∇²w = k w`. Con `λ = √(k/G)` y un lado que ondula con número de onda q, el decaimiento es `μ = √(λ² + q²)` y la energía por longitud es `½Gμw² ≈ ½[√(kG)·w² + G/(2λ)·w,s²]`. Derivando respecto a k y a G se obtienen las integrales que pide Vlasov:

```text
∫w² dA = w²/(2λ) − w,s²/(4λ³)        ∫|∇w|² dA = λw²/2 + 3w,s²/(4λ)
```

En una esquina convexa las franjas dejan una cuña; en una entrante se solapan. La diferencia es `½·C·G·w²`, con ψ el giro del borde:

```text
C(ψ) = ∫₀^∞ 4 senh(ψx) / [senh(πx)·cosh((π + ψ)x)] dx
```

Vale 0,601987 a 90°, −4/π a −90° y ψ/2 en giros pequeños. Sale de la transformada de Laplace del contenido de calor de un polígono. Es exacta para asiento uniforme. No depende de k, así que no aporta a `∫w²`. El 3/4 habitual es la energía de una superficie supuesta y, por tanto, una cota superior.

## 6. Losa sobre suelo por capas

La losa se da por su respuesta sobre unos muelles de referencia `K₀`: asientos `w₀` y flexibilidad `C`. Con `s(P)` el asiento del suelo y `g ≥ 0` la separación:

```text
w = s(P) − g        w = w₀ + C (K₀ w − P)
```

Es Newton con la flexibilidad tangente de `settlement`. Dentro de cada paso, una celda tiene como incógnita su fuerza o su separación, y cambia de lado si sale negativa. Un suelo elástico lineal se resuelve en un paso, sin iterar módulos. El módulo de cada celda es presión entre asiento, y `zone_moduli` da el de una zona: fuerza entre volumen desplazado. `corrections` son las fuerzas que, sobre los muelles de referencia, dan el mismo resultado.

El sistema de cada paso se resuelve por residuos mínimos generalizados (GMRES), sin formar `C`: basta con que la losa sepa dar los asientos de unas fuerzas. El suelo reparte las fuerzas con suavidad y la losa solo se opone a ondas largas, así que bastan pocas direcciones con cualquier número de celdas. Las pasadas que buscan qué celdas se despegan usan un residuo de 1e-7, y la última, de 1e-13. Se admite hasta 1e-8 si ya no baja: los asientos de una losa casi rígida pierden cifras.

El asiento de una celda es la media de cuatro puntos de Gauss. Con el del centro el cuadrado rígido salía peor: 0,925 frente a 0,904 con 5 celdas por lado.

## 7. Vlasov

`ψ = senh[γ(1 − z/H)]/senh γ`. Las integrales son cerradas; con γ < 0,03 se usa la serie. `(γ/H)² = (1 − 2ν)/[2(1 − ν)] · ∫|∇w|²/∫w²` es la condición de energía mínima respecto a γ.

## 8. Comprobaciones

Las columnas con varios valores van de malla gruesa a fina.

| Caso | Referencia | Error |
| --- | --- | --- |
| Lámina actual, matrices, fuerzas y masa | Huella de 64 bits antes y después | idéntica |
| Placa contralaminada de 4×3 m, 16×16, flecha | Navier con cortante | −0,12 % cuadriláteros; −0,33 % triángulos |
| Placa de 3×5 m, momento débil, triángulos de 16 y 32 | Navier | 7,9 y 2,3 % |
| Viga T nervada, cuadriláteros | Viga a mano | −2,48, −0,62, −0,15 y −0,04 % |
| La misma, triángulos 64×8 | Viga a mano | +0,17 % |
| Parcela distorsionada con acoplamiento y giro en el espacio | Deformación constante | menor que 1e-9 |
| Rectángulo ortótropo de dos triángulos en su plano | Viga | menor que 1e-9 |
| Placa libre con temperatura, también alabeada | Sin tensión | residuo de 1e-11 o menos |
| Pandeo por calor, 8×8 | Carga exacta | aparece a 1,03, 1,00 y 1,02 veces |
| Carga uniforme normal al borde | Tensión exacta | menor que 1e-9 |
| Carga lineal en el borde, triángulos de 2, 4 y 8 | Tensión exacta | 16,8, 8,4 y 4,2 % |
| Placa ancha con carga puntual, 32 celdas, flecha bajo la carga | kei | −0,12, +0,09 y −0,09 % |
| La misma a 2,5 longitudes características | kei | −0,35, −0,37 y −0,33 % |
| Viga libre sobre el suelo, 32 celdas | Hetényi | 0,014, 0,35 y 0,095 % |
| Viga que se despega, 40 celdas: flecha | Contacto de π/λ | 0,03, 0,24 y 0,07 % |
| La misma, longitud de contacto, 4 o 5 pasos | π/λ | −0,08, −0,10 y −0,09 % |
| Recorte sin tracción | 2500×2500 puntos | fuerza 4,2e-6 |
| Tangente sin tracción | Diferencias centrales | 7e-9 |
| Losa rígida inclinada, tres mallas | Integral del polígono comprimido | menor que 3e-6 |
| Losa rígida en Pasternak | k·A + √(kG)·P + G·ΣC | 1e-12 |
| Suelo exterior, cuadrado y con esquina entrante | Suelo mallado y extrapolado | 0,01 y 0,12 % |
| Disco rígido, 6 y 12 celdas | Boussinesq | asiento 2,2 y 0,85 %; presión interior 7,4 y 3,4 % |
| Losa sobre los módulos hallados, y con las correcciones | El asiento de `raft` | menor que 1e-9 |
| Reacción total del suelo | Carga | menor que 1e-9 |

Donde hay tres valores y no se dice otra cosa, son cuadriláteros, triángulos y malla mixta.

- **Losa de 6×4 m sobre una capa de 9 m.** Rígida, la esquina recibe 3,25 veces la presión del interior. Flexible y con carga uniforme, el módulo de la esquina es 1,54 veces el del interior.
- **Ciclo de Vlasov.** Losa de 6×4 m con tres columnas, desde γ = 1: 25 vueltas hasta 1e-10, γ = 2,294. El trabajo de la carga es máximo ahí; una variación del 1 % a cada lado lo confirma. La prueba falla si se quita la corrección por pendiente de `∫w²` y `∫|∇w|²` en los lados.
- **Consolidación.** Las presiones halladas, puestas en `settlement`, dan los asientos de la losa a 1e-8.

Tiempos de `raft` por la API, en `release`, en un equipo de 4 núcleos ocupado con otras compilaciones. Losa de 30×30 m con 36 columnas y tres combinaciones, dos de ellas con el 6 % de la base despegada:

| Láminas | Terreno | Combinación sin despegue | Combinación con despegue | Total |
| --- | --- | --- | --- | --- |
| 900 | 0,3 s | 0,7 s | 1,0 s | 3 s |
| 3025 | 5,3 s | 3,8 s | 7,8 s | 25 s (20 s de CPU) |

Con consolidación por índices, la flexibilidad cambia en cada paso: 900 celdas tardan de 14 a 18 s por combinación.

## 9. Límites

- Láminas lineales y de pequeños desplazamientos. No hay deslizamiento entre capas ni entre nervio y losa.
- El cortante de una sección supone flexión cilíndrica. Los nervios repartidos no dan la flexión local entre ellos.
- El triángulo con carga lineal en el borde es de primer orden junto a él.
- El suelo exterior de dos parámetros necesita terreno libre en unas pocas veces `1/λ`. No sirve para un hueco pequeño ni para dos losas próximas. En la esquina es exacto con asiento uniforme.
- Vlasov impide el movimiento horizontal y es más rígido que el suelo, sin límite con ν cerca de 0,5. `raft` no tiene ese defecto.
- `raft` no cuenta rozamiento ni giro dentro de una celda. La presión de una losa rígida no tiene límite en el borde: con n celdas iguales por lado, un cuadrado asienta cerca de 0,22/n de más. La memoria y el tiempo crecen con el cuadrado de las celdas.
- Un módulo puede salir negativo o enorme si una celda aprieta un suelo que no baja allí. Entonces solo sirven las correcciones.

## 10. Conexión con el modelo

Son datos del modelo, no un método. Un documento sin ellos da los mismos bytes.

**Láminas de tres nudos.** `model.shells[].nodes` acepta tres. `Slab` reúne los dos elementos. Un lado de triángulo que toca un cuadrilátero es recto en su plano (`beside_quads`); la API lo deduce de los nudos que comparten. El resto del motor trataba cuatro esquinas fijas: pisos, bandas, paneles de carga, barras de losa y punzonamiento recorren ahora los nudos que haya.

Losa de Navier de 6×4 m, error en el centro con los momentos promediados en el nudo:

| Celdas por lado | Todo triángulos: flecha, Mx, My | Una celda de cada tres sin partir |
| --- | --- | --- |
| 8 | −0,1 %, 6,4 %, 1,7 % | −0,5 %, 4,4 %, 1,6 % |
| 16 | 0,0 %, 1,9 %, 0,3 % | 0,1 %, 1,7 %, 0,2 % |
| 32 | 0,0 %, 0,5 %, 0,1 % | 0,1 %, 0,5 %, 0,2 % |

**Límite: triángulos en un borde libre con torsión.** Placa libre de 2×2 m, de 0,02 y 0,2 m de espesor, con una fuerza en una esquina que da una torsión de 3000 N·m/m. Con 8, 16 y 32 celdas por lado, la primera fila de triángulos da `Mx` y `My` de 5800 a 6400 N·m/m, que no existen y no bajan al refinar. En la placa delgada bajan a unos 200 en la segunda fila, y los cuadriláteros no pasan de 160 en ninguna. La media de la torsión es exacta en todas. La causa probable, sin demostrar, es que la malla no resuelve la capa del borde, de ancho parecido al espesor. Remedio: cuadriláteros a lo largo de los bordes libres.

**Límite: triángulos en un borde apoyado en su plano.** Una lámina de 8×4 m, sujeta en X en sus dos lados cortos y calentada, tiene `Nx` uniforme. Con triángulos y el giro normal libre en los apoyos, `Nx` va de 0,02 a 1,6 veces el exacto en los elementos del extremo, igual con 2, 4 y 8 celdas en el lado. La reacción repartida pide los momentos ±qℓ²/8 y un nudo libre no los da. Con el giro normal fijo es exacto.

**Suelo bajo las láminas.** `model.shell_beds`. `Founded` es la lámina con su suelo en un solo elemento: así su matriz, sus fuerzas en los nudos, los cortes por piso y las bandas cuentan el empuje del suelo, y el equilibrio cierra. Los bordes y esquinas exteriores van en la lámina que los toca.

La presión y la resultante son sumas de desplazamientos con factores constantes (`engine-analysis::ground`). Combinaciones, modos y pasos de tiempo las tratan como cualquier otra respuesta. En un nudo, la presión es la media de las láminas que se juntan en él, ponderada con su área. Con segundo parámetro, los nudos del borde dan solo `k w`: la fuerza a lo largo del borde no es una presión y está en la resultante.

`beyond` es obligatorio con segundo parámetro, porque ninguna de las dos respuestas es segura por defecto. Una lámina descansa en un solo suelo. Dos suelos contiguos con terreno exterior se rechazan: contaría dos veces el lado común.

El suelo tira donde la losa se levanta. `min` negativo lo dice, y `API-W-GROUND-TENSION` avisa con el peor nudo y la peor combinación. Con combinaciones no mira los casos sueltos, que solo son sus partes. En el espectro mira el mínimo de `seismic_combinations`; las envolventes no tienen signo. En los métodos de vibración solo mira si hay `static_loads`, y en `movingLoads`, nunca: sin el peso, media vibración tira.

**Secciones.** `model.shell_materials` y `model.shell_sections`. `Faced` añade a la sección la altura de sus dos caras y su deformación libre por grado en cada una, así que temperatura media y gradiente son lo mismo en capas, nervios y matrices dadas. La altura de la cara sitúa el rozamiento del suelo. Una lámina con `section` no lleva espesor ni ley; su espesor en los resultados es la distancia entre caras. `concrete_design.slabs` la rechaza: el diseño supone una losa maciza de un material.

**Cargas.** Dos variantes nuevas de `MemberLoad`. `SurfaceNodal` lleva las fuerzas en los nudos que calculó el propio elemento, para la presión variable y el borde. `SurfaceStrain` es la deformación sin tensión. Al recuperar y al formar Kg se resta, por lo que una lámina sujeta y caliente pandea. Kg recibe las cargas de los casos de referencia; antes recibía una lista vacía. Sin temperatura, la operación es la misma y los bits también.

La temperatura no es peso: un caso con ella no sirve de masa. `masses_from_case` rechaza la presión variable y la carga de borde, que no lee; `system_case` las cuenta. El peso propio actúa en el plano de los nudos: en un muro con la sección fuera de él falta un momento.

**Losa sobre terreno por capas.** Método `raft`. Cada lámina de la losa es una celda. La estructura se factoriza una vez sobre muelles de referencia (`engine-analysis::patches`), con módulo del orden del terreno: el resultado no depende de él. Por combinación se hallan los asientos de las celdas, se acoplan con el terreno (sección 6) y se resuelve otra vez con las correcciones como cargas de superficie. Así las fuerzas de las láminas, los pisos, las bandas y el control de equilibrio de cada nudo cuentan la presión hallada. El asiento de una celda es el trabajo de una presión unidad, el conjugado de esa carga.

Un terreno sin índices de consolidación es lineal, y su flexibilidad sirve para todas las combinaciones. Las medias de `raft` redondean las distancias a 2⁻³⁶ m (1,5e-11 m) para reutilizar las integrales de celdas iguales; `settlement` no redondea y da los mismos bits que antes.

Se piden rectángulos con los lados en las mismas dos direcciones, porque el asiento de `settlement` es el de un rectángulo cargado. Otra malla exigiría repartir cada lámina en rectángulos o integrar triángulos.

| Comprobación por la API | Resultado |
| --- | --- |
| Losa casi rígida de 6×4 m, carga a 0,3 m del centro | toda la base apoya; fuerza y momento de la carga a 1e-7 |
| La misma, carga a 1,5 m, fuera del núcleo central de 1 m | se despega; fuerza y momento a 1e-7; asientos en un plano a 5e-7 m, por su flexión |
| Losa de 0,35 m con despegue: las presiones halladas, puestas en `settlement` | dan el asiento más la separación a 1e-8 |
| La misma losa sola en `linearStatic` bajo la carga y esas presiones | misma flexión a 1e-8 y mismas fuerzas; los apoyos no toman nada |
| Losa girada 0,6 rad, y en kN y m | iguales a 1e-6 |
| Combinaciones con el viento en los dos sentidos | una es el espejo de la otra |
| Capa que consolida por índices | varios pasos, más asiento y la misma resultante |

**Losa que se despega de un módulo de balasto.** `compression_only` en `shell_beds`, solo en `nonlinearStatic`. El análisis no cambia: las láminas son una contribución lineal, y el suelo de cada una, con la tangente exacta de la sección 4, un `NewtonElement` más. La energía es convexa y Newton acorta la corrección que se pasa, como con las fibras. Sin desplazamientos la tangente es la del contacto completo, así que el primer paso es el lineal. Al recuperar, la fuerza del suelo se suma a la de la lámina en los cortes por piso y banda, y a las reacciones. `contact` es área que apoya entre área total.

No admite combinaciones: es el límite que ya tenía el método, y las cargas que actúan juntas van en un caso. El rozamiento sigue actuando donde la losa se levanta. Con segundo parámetro se rechaza: en la zona levantada la superficie del terreno tiene su propio desplazamiento, y estos elementos no tienen grados de libertad para él.

| Comprobación por la API, malla de 7×4 celdas con triángulos y cuadriláteros | Resultado |
| --- | --- |
| Losa casi rígida de 6×4 m, carga a 1,6 y 2,3 m del centro | contacto 3 (L/2 − e) y presión en triángulo de máximo 2P/(3 (L/2 − e) B), a 1e-4, aunque el borde del contacto cae dentro de las láminas |
| Losa de 0,5 m que no se despega, en dos pasos | la de `linearStatic`: presiones a 1e-3 Pa; fuerzas de láminas y de una banda a 1e-2 N |
| Carga fuera de la base | error; no hay resultados |

La losa de 30×30 m de la tabla de `raft`, sobre 3 MN/m³ y con el 2 % de la base despegada, converge en 3 iteraciones: 4,5 s con 900 láminas y 15 s con 3025, en el mismo equipo ocupado.
