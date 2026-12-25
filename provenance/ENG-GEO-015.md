# Bitácora de sala limpia · ENG-GEO-015

- Ticket / PR: MAM-1055, peor estado de una zapata con fuerzas que no actúan juntas. Sin PR.
- Autor: Amp, subagente · 2026-12-24 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: `largest_in_box` y `Extreme` en el módulo `footing` de `engine-geo` (API Rust); la integración queda para el integrador.
- Fuentes permitidas usadas: ninguna externa; no se leyó ninguna URL. Son conocimiento general, no verificado en su fuente: la hessiana de una integral sobre un dominio que se mueve, los coeficientes de Bernstein como cotas de un polinomio en una caja, la concavidad de la media geométrica y la búsqueda por patrones de Hooke y Jeeves.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate. Los polinomios se calcularon con SymPy fuera del repositorio.
- Validación: analítica y con cajas al azar, en `crates/engine-geo/tests/extremes.rs` y en programas de usar y tirar.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Problema

Un espectro da el mínimo y el máximo de `N, Mx, My, Hx, Hy`, que no ocurren a la vez. Cualquier punto de esa caja puede darse. Se pregunta en qué comprobaciones de una zapata rectangular rígida, sobre terreno que solo empuja, basta mirar los 32 vértices.

Lo que llega a la base es una función afín de las cinco fuerzas: el canto `t` suma `t H` a los momentos, y el peso, el agua y la excentricidad del nudo suman constantes o múltiplos de `N`. Una función convexa, o cuasiconvexa (con `{f ≤ c}` convexo para todo `c`), sigue siéndolo tras un cambio afín, y su máximo en una caja está en un vértice. `F = (N, My, −Mx)` son las fuerzas en la base y `φ = (1, x, y)`. Un cambio afín lleva la zapata al cuadrado unidad.

## 2. Resultado

| Comprobación | ¿Basta con los vértices? | Por qué |
|---|---|---|
| Existencia de equilibrio | Sí | demostrado, 3 |
| Presión máxima | Sí | demostrado, 4 |
| Fracción mínima de contacto | Sí | demostrado, 5 |
| Vuelco de cada borde y flotación | Sí | demostrado, 6 |
| Deslizamiento sin adherencia | Sí | demostrado, 6 |
| Deslizamiento con adherencia en el área de contacto, nudo en el centro y lados paralelos a los ejes de las fuerzas | Sí | demostrado, 7 |
| El mismo, con el nudo fuera del centro | No | contraejemplo, 7 |
| Mayor momento hacia arriba de un corte, momento en un solo eje | Sí | demostrado, 8 |
| El mismo, momento en dos ejes | No, aunque casi siempre | contraejemplo numérico, 8 |
| Menor momento de un corte (cara superior) | No | contraejemplo, 8 |
| Cortante de un corte | No | contraejemplo, 8 |
| Capacidad portante, Terzaghi (carga vertical, zapata corrida o cuadrada) | Sí | demostrado, 9 |
| Capacidad portante, Meyerhof, Hansen y Vesic | No | contraejemplos, 9 |

## 3. Equilibrio

Lo hay si `N > 0` y la resultante dista del borde más que la tolerancia. Cada borde da `ℓ(e) > tol`, con `ℓ` afín; por `N` es una desigualdad lineal en `F`. La intersección es convexa: si los vértices tienen equilibrio, toda la caja lo tiene.

## 4. Presión máxima

`θ(F)` es el plano de presión y `H = ∫_{q>0} φφᵀ dA`, con `dθ = H⁻¹ dF`. El valor del plano en la esquina `v` es `p_v = θ·φ(v)`. Al derivar otra vez solo se mueve la recta `L` donde `q = 0`:

`D²p_v[dF, dF] = −∫_L (dθ·φ)² (w·φ) ds / |∇q|`, con `w = H⁻¹φ(v)`.

`dθ·φ` es una función afín cualquiera sobre `L`. Con `w₁` y `w₂` los valores de `w·φ` en los extremos de `L`, integrar da que la forma no es negativa si y solo si `3w₁ + w₂ ≤ 0`, `w₁ + 3w₂ ≤ 0` y `w₁² + 4w₁w₂ + w₂² ≥ 0`.

Basta la esquina `v` con más presión. Tras un cambio afín, la parte comprimida es el cuadrado unidad sin el triángulo de la esquina opuesta, de catetos `p, q ∈ (0, 1]`: `q = 1` da los trapecios (levantamiento de un lado, tras reescalar) y `p = q = 1` el triángulo. Multiplicadas por `det H > 0`, las tres condiciones son polinomios en `p, q`. Todos sus coeficientes de Bernstein en `[0, 1]²` son positivos, en aritmética exacta: mínimos `1/144`, `1/144` y `1/55296`, y `1/3456` para `det H`. Un polinomio no baja del menor de ellos, así que `p_v` es convexa. No basta con el signo: con un lado levantado por igual, `w₁ = 1` y `w₂ = −5`, y las condiciones se cumplen por el margen `1 − 20 + 25 > 0`.

La esquina más cargada es la del cuadrante de la resultante, por simetría. `θ` es C¹ y la presión máxima es el mayor de los `p_v`, así que al cambiar de cuadrante la pendiente solo puede subir. Con contacto completo `p_v` es lineal. Luego **la presión máxima es convexa en `(N, Mx, My)`**. En una dirección es `2N²/(3L(BN/2 − M))`, y en una esquina `3N³/(8 m₁ m₂)`, con `mᵢ` los momentos respecto a los bordes. La prueba es para rectángulos; no se estudiaron otras plantas.

## 5. Fracción de contacto

Depende solo de `e`. Una curva de área constante se recorre con `(p eˢ, q e⁻ˢ)` en el pentágono y con `(a + s, b − s)` en el trapecio de lados `a` y `b`. Su curvatura tiene el signo de `det(F, F′, F″)`, que es

- pentágono: `p²q² (2 − pq)(2 − p²q²)(p²q² − 4pq + 6)/1728 > 0`;
- trapecio: `(a + b)⁴/864 > 0`;
- triángulo: el área es `8 e₁ e₂`, con las distancias a los dos bordes, y sus curvas son hipérbolas.

El área es C¹, así que las curvas no tienen esquinas: son cerradas, siempre giran hacia el centro y encierran un conjunto convexo. `{contacto ≥ c}` es convexo en `e`, y también en `(N, M)` porque es un cono. El menor contacto está en un vértice.

## 6. Vuelco, flotación y deslizamiento sin adherencia

Vuelco: para un borde, lo que vuelca es la suma de las partes negativas de los momentos de cada acción y lo que resiste, la de las positivas. La razón no crece con ninguno de esos momentos. El de la fuerza `N` depende solo de `N`; el del momento, solo de `Mx, My, Hx, Hy`; el peso y el agua no cambian. Cada uno alcanza su mínimo en un vértice de sus propias variables, luego los dos a la vez en uno de la caja. Vale para plantas convexas o no.

Flotación: la razón depende solo de `N` y no crece con él.

Deslizamiento: `|H| / (μ N + P)`, con `N` cero si es negativo. `|H|` es convexa y no comparte variables con `N`.

## 7. Deslizamiento con adherencia

La resistencia es `μN + c A(N, M) + P`. `A` es cuasicóncava, y sumada a `μN` puede dejar de serlo.

**Nudo en el centro.** Con `M` y `H` fijos, al crecer `N` la resultante va hacia el centro y `A` no baja (5). El peor `N` es el menor. Con `N` fijo, `A` es cóncava en cada excentricidad por separado. En el triángulo y en el trapecio con la excentricidad que no cambia su forma, es lineal; en la otra del trapecio la segunda derivada es una fracción de sumas de cuadrados y productos positivos, con signo menos. En el pentágono es un cuadrado por un polinomio de grado `(9, 12)` y factores de signo conocido; el polinomio es `≤ 0` por Bernstein exacto, al partir el cuadrado en cuatro. Con lados paralelos a los ejes, cada una de las cuatro fuerzas mueve una sola excentricidad, y `{|H| ≤ k (μN + cA + P)}` es convexo en ella. Una función cuasiconvexa en cada variable tiene su máximo en un vértice.

**Nudo fuera del centro.** Al crecer `N` la resultante va hacia el nudo y el contacto puede bajar. En una zapata de 2 m × 3 m, con el nudo a 0,8 m del centro y un momento `M` hacia el centro, `R = μN + 9c (0,2 + M/N)` es mínima en `N = √(9cM/μ)`. Con `μ = 0,4`, `c = 70 kPa` y `M = 100 kN·m` es 397 kN, y entre 250 y 700 kN la razón supera en un 7,8 % a la de los extremos.

## 8. Cortes

Para `∫_S k q dA`, con `k = 1` (cortante) o la distancia al corte (momento), la segunda derivada es `∫_L (dθ·φ)² (k·1_S − w·φ) ds / |∇q|`, con `w = H⁻¹ ∫_{S, q>0} k φ dA`. El peso uniforme es constante y no cambia nada.

**Un eje.** Con `u` la distancia de la resultante al borde apretado, `a` el vuelo y `a ≤ 3u`, por metro de ancho:

- momento: `N g(u)`, `g = a²/(3u) − a³/(27u²)`, con `g″ = (2a²/(3u³))(1 − a/(3u)) ≥ 0`. Si `a > 3u` es `N (a − u)`, lineal. Es convexo en `(N, M)`, también visto desde el otro borde, porque los momentos de los dos lados se diferencian en una función lineal. El mayor está en un vértice. El menor no: con `M` fijo hay un mínimo interior en `18u² − (9h + 3a)u + 2ah = 0`, `h = B/2`;
- cortante: `N f(u)`, `f = 2a/(3u) − a²/(9u²)`, con `f″ < 0` si `u < a/2`. Con `M` fijo tiene un máximo interior en `12u² − (6h + 3a)u + 2ah = 0`. Con `B = L = 1 m`, `a = 0,25 m` y `M = 100 kN·m` es de 243,2 kN en `N = 247,8 kN`; en `N = 222` y `400 kN` es de 222 kN: un 9,4 % más.

**Dos ejes.** La forma del momento toma valores negativos (por ejemplo `p = 0,983`, `q = 0,117` y el corte a 0,0075 del borde), así que el mayor momento tampoco es convexo. El exceso es raro, pero puede ser grande con el nudo fuera del centro, ver 11.

## 9. Capacidad portante

El uso es `N/(q_u B′L′)`, con `B′ = m₁/N`, `L′ = m₂/N` y `mᵢ` cóncavas y positivas en `F`.

**Terzaghi** solo admite carga vertical y zapata corrida o cuadrada, donde sus factores son constantes: `q_u = k₀ + k₁B′`. El uso es `N⁴/(m₁ m₂ (k₀N + k₁m₁))`, y `{≤ c}` es `N ≤ (c m₁m₂(k₀N + k₁m₁))^{1/4}`, con el lado derecho cóncavo. Vale si el método admite toda la caja; entre zapata cuadrada y corrida da error, y los vértices no avisan de ello.

**Contraejemplos** de los demás:

- el factor `ζ_γi = (1 − θ/φ)²` de Meyerhof se anula cuando la inclinación pasa de `φ`: en arena con poca sobrecarga el uso tiene un pico cerca de `N = H/tan φ`. En la prueba, un 3,5 % sobre los extremos;
- con `D > 0` y lados distintos, el ancho completo `B` de `D/B` pasa a ser el otro lado cuando `B′ = L′`. La capacidad **salta** ahí, y el salto puede quedar dentro de la caja. Vale para los tres métodos, incluso sin fuerza horizontal.

Hansen además da error si hay fuerza horizontal a lo largo de `L′`, y Hansen y Vesic si la base desliza con su adherencia sobre `B′L′`. Dentro de la caja puede darse alguno de esos errores sin que aparezca en los vértices.

## 10. Búsqueda

Donde los vértices no bastan, `largest_in_box` busca el mayor valor de una función de una a ocho variables:

1. evalúa los vértices y el punto medio de cada arista, solo de las variables con ancho;
2. con la primera variable en cada extremo y en el medio, sube desde el mejor punto (o desde cuatro como mucho si empatan) con pasos por ejes de 1/8 a 1/1024 del rango, y repite el avance completo cuando mejora;
3. una mejora menor de 1e-9 relativo se toma como redondeo. En las zonas llanas el redondeo desviaba la subida: el cortante vale `N` exacto mientras todo el contacto cae más allá del corte.

La primera variable es la fuerza vertical en la base y, si su rango es positivo, se recorre por razones iguales. Lo que pasa cerca del vuelco ocupa una parte minúscula de un rango ancho. Con pasos iguales el error medido llegaba al 2,8 %.

La presión y los cortes dependen solo de `(N, Mx, My)` en la base. Con lados paralelos a los ejes de las fuerzas, cada momento tiene su propio rango y basta con tres variables; si no, hay que dar las cinco.

Es una búsqueda local determinista: el valor devuelto siempre se alcanza en un punto de la caja y nunca es menor que el del mejor vértice, pero no es una cota superior. Su error se midió, no se demostró.

**Varias columnas.** `largest_in_wide_box` sirve cuando los vértices son demasiados. Si el mayor valor está en un vértice y ningún otro es un pico, va a él cambiando una variable cada vez. Si no, hace lo mismo desde varios puntos que da quien llama y sube desde los cuatro mejores. ENG-GEO-019 da su error medido.

## 11. Comprobación con cajas al azar

Cajas con zapatas de 1 a 5 m (una de cada diez, de lados 1 a 12), con y sin canto, con el nudo centrado o a una distancia de hasta 0,3 lados del centro. Las hay sin ancho en alguna variable, muy finas, con `N` pequeña o de tracción en la columna, y con los momentos escalados hasta dejar un vértice a entre 1e-1 y 1e-6 del vuelco. Solo cuentan las que tienen equilibrio en los 32 vértices, y en la capacidad, las que el método admite en ellos. El exceso es lo que un punto interior supera al mejor vértice, partido por el valor de este; en los cortes, por ese valor más el del peso.

**Donde está demostrado.** 3 000 000 de cajas con 40 puntos cada una, la mitad con el nudo centrado: exceso cero en presión, contacto, vuelco, flotación y deslizamiento sin adherencia, y ningún punto sin equilibrio. Deslizamiento con adherencia y nudo centrado (1 500 000 cajas): 6e-16. Otras 460 000 cajas, además con ascensos desde el mejor punto: lo mismo. Terzaghi, en unos 1 800 casos: cero. Mayor momento hacia arriba de un corte en un eje (180 000 cajas): cero.

**Donde no.** Con ascensos. "Dos ejes" son 100 000 cajas con el nudo en cualquier sitio y 80 000 centradas; "un eje", 80 000 centradas. En la última columna, la parte de las cajas de dos ejes con nudo en cualquier sitio donde el exceso pasa del 1 %.

| Comprobación | Mayor exceso, un eje | Mayor exceso, dos ejes | Pasa del 1 % |
|---|---|---|---|
| Deslizamiento con adherencia, nudo descentrado | – | 26 % (50 % en 1 500 000 cajas sin ascensos) | 0,05 % |
| Capacidad, Meyerhof | 9,4 % | 21 % | 0,09 % |
| Capacidad, Hansen | 2,4 % | 7,1 % | ninguna |
| Capacidad, Vesic | 3,1 % | 16 %, y casos en que desliza dentro y no en los vértices | 0,06 % |
| Cortante menos el peso | 18 % | 97 % | 1,9 % |
| Momento hacia arriba menos el peso | 0 | 15 % (60 % en las cajas de la tabla siguiente) | 0,01 % |
| Momento hacia abajo | 83 % | 100 % | 5,6 % |

Con el nudo centrado, el exceso del mayor momento hacia arriba con dos ejes no pasó de 2,1e-10 en 180 000 cajas. Es solo evidencia numérica: no está demostrado.

Con `D = 0`, sin el salto de la sección 9, Hansen no tuvo exceso (68 000 cajas), Vesic 1,7e-4 y Meyerhof 9,7 %. Sin fuerza horizontal y con `D = 0` ninguno lo tuvo, en 8 000 cajas. También es solo evidencia numérica.

**Error de la búsqueda.** Contra 41 ascensos con paso final 1e-5, 40 de ellos desde puntos al azar, en 60 000 cajas (20 000 de cada clase: nudo en cualquier sitio, centrado, y un eje centrado). La referencia también es una búsqueda, no una cota.

| Comprobación | Mayor error | Cajas con error mayor que 1e-4 | que 1 % | Evaluaciones, media en dos ejes / un eje |
|---|---|---|---|---|
| Deslizamiento con adherencia | 1,2e-7 | 0 | 0 | 280 / 157 |
| Capacidad, Meyerhof | 4,0 % | 31 | 6 | 164 / 80 |
| Capacidad, Hansen | 8e-11 | 0 | 0 | 130 / 79 |
| Capacidad, Vesic | 2,6 % | 22 | 3 | 164 / 80 |
| Cortante menos el peso | 1,5 % | 227 | 6 | 173 / 59 |
| Menor cortante | 1,3 % | 158 | 3 | 188 / 62 |
| Momento hacia arriba | 3e-8 | 0 | 0 | 168 / 57 |
| Momento hacia abajo | 8e-6 | 0 | 0 | 187 / 62 |

Cada búsqueda tardó de 0,07 a 0,32 ms, con la presión y la capacidad incluidas, en un orb compartido con otras tareas.

## 12. Fallo encontrado en `Plan::cut`

No se corrigió aquí, porque `footing/geometry.rs` no es de este ticket. Con presión casi uniforme, `pressed` integra en ejes con origen en la recta `q = 0`, que queda muy lejos, y pierde todas las cifras. En una zapata de 2 m × 3 m con 600 kN y un corte a 0,7 m del borde, el momento exacto es 73,5 kN·m. Con `e/B = 1,5e-9` sale 333 kN·m; con `1,5e-11`, −1,08e6 kN·m; con `1,5e-13`, 4,7e10 kN·m. La fuerza pierde menos: 3e-4 relativo en ese último caso. Una excentricidad de ese tamaño es la que deja el redondeo en una estructura simétrica. Los programas de 11 usan la forma cerrada con contacto completo para no medir ese error. Arreglo mínimo: si `f ≥ 0` en todos los vértices del polígono, integrar con `Moments::of` y `load = matriz · f`, sin cambiar de ejes.

## 13. Límites

- Las pruebas valen para plantas rectangulares, salvo 3 y 6. El peso y el agua se toman constantes.
- La búsqueda puede perder un pico estrecho lejos de los vértices y de los puntos medios, y en un salto se queda a un paso de él.
- El punzonamiento, la fisuración y el uso de las secciones no se estudiaron.
