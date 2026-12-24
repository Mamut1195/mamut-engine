# Bitácora de sala limpia · ENG-GEO-007

- Ticket / PR: MAM-1055, zapata rígida: presión de contacto, cortes, área efectiva y estabilidad. Sin PR.
- Autor: Amp, subagente · 2026-12-24 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: módulo `footing` de `engine-geo` (API Rust); la integración con JSON, TOML y Python queda para el integrador.
- Fuentes permitidas usadas: ninguna externa; no se leyó ninguna URL. Son conocimiento general, no verificado en su fuente: los momentos de un polígono por el teorema de Green, el recorte de Sutherland–Hodgman, la envolvente convexa de Andrew, el método de Newton amortiguado con búsqueda de Armijo, la convergencia local del Newton semisuave (Qi y Sun, 1993), el bloque triangular de presiones con levantamiento en una dirección, el área efectiva `B − 2e` (Meyerhof, 1953) y la resistencia al deslizamiento como fricción más adhesión más empuje pasivo. No se abrió ninguna norma.
- Derivaciones propias: las de este documento, incluida la pirámide de presiones con contacto en una esquina.
- Código de terceros copiado: ninguno. No se añade ninguna crate.
- Validación: analítica, en `crates/engine-geo/tests/footing.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Problema

Una zapata rígida de planta poligonal simple `P` (convexa o cóncava) recibe en su base una fuerza vertical `N > 0` (compresión) y momentos `Mx`, `My` respecto a un punto dado. El terreno empuja y no tira. Se busca la presión `q(x, y) ≥ 0` en equilibrio con la carga. La base rígida gira como un plano, así que `q = max(0, a + b x + c y)`. Unidades: N, m y Pa; no kPa, a diferencia del perfil del mismo crate.

Signos: momentos como vector con la regla de la mano derecha y z hacia arriba. La resultante actúa en `e = (x₀ + My/N, y₀ − Mx/N)`. Así, `My > 0` carga el lado +x y `Mx > 0` el lado −y.

Además: la fuerza y el momento de la presión sobre la parte de la planta a un lado de una recta, el área efectiva, el vuelco respecto a cada borde de la envolvente convexa, el deslizamiento y la flotación.

## 2. Contacto completo

Con `φ = (1, x, y)` y `F = N (1, eₓ, e_y)`, el equilibrio es `∫ q φ dA = F`. Si `q = θ·φ` es positivo en todo `P`, entonces `H θ = F`, con `H = ∫ φ φᵀ dA`: área, momentos estáticos y momentos de segundo orden, producto de inercia incluido. Se calculan exactos por Green sobre las aristas. El contacto es completo si `θ·φ ≥ 0` en todos los vértices, porque una función lineal alcanza su mínimo en un vértice. En el borde del núcleo, la presión es cero en un vértice.

## 3. Contacto parcial

### 3.1 Potencial

`Φ(θ) = ½ ∫ (θ·φ)₊² dA − θ·F`. Es convexa y C¹, con gradiente `g(θ) = ∫ (θ·φ)₊ φ dA − F`, el residuo de equilibrio, y hessiana `H(θ) = ∫_{θ·φ>0} φ φᵀ dA` donde existe. Un mínimo de Φ es una presión en equilibrio, y viceversa.

### 3.2 Existencia

Si `e` está en el interior de la envolvente convexa `K` de `P`, Φ crece sin límite en toda dirección `d ≠ 0`. Si `d·φ > 0` en alguna parte de `P`, `Φ(t d)` crece como `t²`. Si `d·φ ≤ 0` en todo `P`, también lo es en `K`, porque es afín. Como no es idénticamente nula, es estrictamente negativa en el interior de `K`, y entonces `Φ(t d) = −t N d·φ(e) → +∞`. Una función convexa y coerciva tiene mínimo, que equilibra la carga. La planta cóncava no cambia el argumento: una resultante en la muesca de una L, fuera de la planta pero dentro de `K`, tiene equilibrio.

### 3.3 No existencia

Si `e` está fuera de `K` o sobre su borde, existe una función afín `ℓ` con `ℓ > 0` en el interior de `K` y `ℓ(e) ≤ 0`. Con `q ≥ 0` en equilibrio, `0 ≤ ∫ q ℓ dA = N ℓ(e) ≤ 0`, así que `q = 0` casi en todas partes, en contradicción con `N > 0`. El resultado lo dice como `NoEquilibrium::ResultantOutside`, con la distancia al borde, en vez de un fallo de convergencia. Con `N ≤ 0` devuelve `NotCompressed`. También declara sin equilibrio una resultante a menos de `EDGE_TOLERANCE = 1e-9` veces `√A` del borde de `K`: ahí la presión crece como el inverso de la distancia o de su cuadrado.

### 3.4 Unicidad

Si `θ₁` y `θ₂` equilibran la carga, `0 = (g(θ₁) − g(θ₂))·(θ₁ − θ₂) = ∫ (p₁ − p₂)(q₁ − q₂) dA`, con `p = q₊`. El integrando no es negativo porque `t ↦ t₊` es creciente, así que es nulo. Donde `q₁ ≠ q₂`, `p₁ = p₂`; donde `q₁ = q₂`, también. La presión es única. Como es positiva en un abierto, los planos coinciden ahí y por tanto son el mismo.

### 3.5 Convergencia

Se parte del plano de contacto completo `θ⁰ = H_P⁻¹ F`. Ahí `Φ(θ⁰) ≤ ½ θ⁰ᵀ H_P θ⁰ − θ⁰·F = −½ Fᵀ H_P⁻¹ F < 0`. Un plano sin área comprimida tiene `θ·φ ≤ 0` en `K`, luego `Φ = −N θ·φ(e) ≥ 0`. Por eso el conjunto de nivel `S = {Φ ≤ Φ(θ⁰)}`, compacto por la coercividad, solo contiene planos con área comprimida abierta y no vacía. En ellos `H(θ)` es definida positiva y depende de `θ` de forma continua. En `S` sus valores propios están acotados entre `μ > 0` y `L`. La dirección de Newton `d = −H⁻¹ g` cumple `g·d ≤ −|g|²/L`. Como `g` es lipschitziana, la búsqueda de Armijo encuentra un paso acotado inferiormente y Φ baja al menos `c |g|²` por iteración. Entonces `|g| → 0` y, por la unicidad, `θ` tiende a la solución. Cerca de ella, `g` es semisuave (lineal a trozos en la posición de la recta `q = 0`) y los pasos completos convergen de forma superlineal.

En la práctica, cuando el área comprimida se reduce mucho (resultante a `δ` del borde), cada paso la reduce en un factor de unos 2/3. Esto se deduce en una dimensión: la recta de la presión que equilibra la carga sobre un tramo comprimido `c ≫ δ` se anula a `2c/3`. Con `δ = 1e-6 √A` hacen falta unas 40 iteraciones.

### 3.6 Cálculo en coma flotante

Los planos cerca del borde tienen coeficientes de hasta 1e23 en unidades normalizadas. Cuatro decisiones mantienen el resultado exacto hasta el redondeo:

1. Unidades normalizadas: longitudes desde la resultante divididas por `√A` y presiones por `N/A`. Así `F = (1, 0, 0)`.
2. Las integrales sobre la parte con `q ≥ 0` se toman en ejes `u` a lo largo de la recta `q = 0` y `v = q/|∇q|`, con `∫∫ g dA = −∮ G du` y `G = ∫₀ᵛ g dv`. Las aristas sobre la recta, que en una planta cóncava unen trozos comprimidos, tienen `v = 0` exacto y no aportan nada. Con Green directo sobre el polígono recortado, su redondeo (unos 1e-16 sobre 2 m) tapaba trozos de 1e-11 de área. Cada arista se recorta por separado, sin construir el polígono. Como `q = |∇q| v`, `∫ q φ` y `∫ q²` salen de los momentos en `v`, sin la cancelación de `a + b x + c y`.
3. El punto de corte de una arista se interpola desde el extremo más cercano a la recta. Desde el lejano se perdían 8 cifras.
4. Se resuelve el paso `H d = −g` (LDLᵀ de 3×3), no el plano siguiente `H θ = F`: el error queda proporcional al paso, no a `θ`.

Cuando los trozos comprimidos son diminutos y están lejos, Φ deja de resolver la bajada de un paso: el ruido es de 3e-11 relativo frente a 1e-14. Por eso un paso también se acepta si reduce el residuo `|g|∞`, para el que la dirección de Newton también desciende (`∇½|g|² · d = −|g|²`). El criterio de parada es `|g|∞ ≤ 1e-13` en unidades de `N` y `N √A`, o `≤ 1e-9` si el residuo ya no baja. Si no se cumple ninguno, se devuelve `ENG-E-0007`; no ocurrió en ninguna prueba.

## 4. Salidas de la presión

El plano en los ejes de la planta, `a = k θ₀ − b eₓ − c e_y`, `b = k θ₁/√A` y `c = k θ₂/√A`, con `k = N/A`. Además: la presión máxima y su vértice, el área comprimida y su fracción, la resultante, y `at(punto)` = `max(0, a + b x + c y)`. Este último no comprueba que el punto esté en la planta.

## 5. Cortes

Para una recta con punto `p₀` y dirección `t`, la parte integrada es la que queda a la izquierda, con normal `n = (−t_y, t_x)/|t|`. Se recorta la planta por la recta (Sutherland–Hodgman) y luego por `q ≥ 0`, como en 3.6. Resultados: `fuerza = ∫ q dA` y `momento = ∫ q n·(x − p₀) dA`. Con contacto completo se integra directamente `a + b x + c y`: los ejes de 3.6 parten de la recta `q = 0`, que se aleja sin límite cuando la presión es casi uniforme, y allí la resta de números enormes perdía todas las cifras. Una prueba cubre excentricidades de 0 a 1 mm. Sirven para la flexión en la cara de la columna y el cortante a una distancia. La suma de los dos lados es `N`, y la diferencia de sus momentos es `N` por la distancia con signo de la resultante a la recta.

## 6. Área efectiva

Solo para plantas hechas con `Plan::rectangle`: `B' = B − 2|e_B|` y `L' = L − 2|e_L|`, centradas en la resultante. Las excentricidades se miden en los ejes del rectángulo girado. Para otro polígono existe la región centralmente simétrica respecto a la resultante, `P ∩ (2e − P)`, que en el rectángulo da `B' × L'`. Pero las expresiones de capacidad necesitan dos dimensiones y su paso a un rectángulo equivalente no es único; en una planta cóncava esa región puede incluso quedar partida. Por eso solo se ofrece para rectángulos, y para el resto se devuelve `ENG-E-0010`. Sin equilibrio, el resultado es `None`.

## 7. Estabilidad

Vuelco: para cada borde de la envolvente convexa, de `P` a `Q` en sentido antihorario, con `t` unitario, una acción `(n, Mx, My)` en el punto `o` da respecto al borde el momento estabilizador `n·[t × (o − P)] − (tₓ Mx + t_y My)`. Si es positivo se suma a `resisting` y, si es negativo, a `overturning`. Así quien llama da por separado, y ya mayoradas, las partes que su norma mayora por separado: peso, carga vertical, momento, empuje con su brazo y subpresión como `n` negativo. Para cada borde, `resisting − overturning` es la suma de los `n` por la distancia de la resultante al borde.

Deslizamiento: demanda `√(Hx² + Hy²)`; resistencia `μ N + c_a A + P_p`, dada por separado. El coeficiente es `μ` o `tan δ` con `δ` en `[0, π/2)`. Quien llama elige el área de adhesión (la de contacto o la efectiva). El empuje pasivo es opcional y la normal no puede ser negativa.

Flotación: la demanda es `u·A` más otras fuerzas hacia arriba y la resistencia es el peso. Supone el agua a presión `u` en toda la base.

No se decide ningún factor de seguridad: se devuelven la demanda y la resistencia.

## 8. Comprobaciones

Todas en `crates/engine-geo/tests/footing.rs`:

- Carga centrada: presión uniforme `N/A`.
- Excentricidad dentro del núcleo en dos ejes: `N/A + N eₓ x/I_y + N e_y y/I_x` en las esquinas y en un punto interior, a 1e-12.
- Sobre el núcleo (`e = B/6`), y a un 0,1 % dentro y fuera: `2N/A` con presión cero en el borde opuesto; dentro, la fórmula lineal; fuera, el bloque triangular.
- Levantamiento en una dirección: `q = 2N/(3L(B/2 − e))` y longitud comprimida `3(B/2 − e)` para cuatro excentricidades, en x y en y.
- Contacto en una esquina, derivación propia. Con la esquina en el origen, la presión `q₀(1 − x/p − y/r)` sobre el triángulo de catetos `p` y `r` es una pirámide de volumen `N = q₀ (p r/2)/3`. Su centroide es la media de sus cuatro vértices, `(p/4, r/4)`. Luego `p = 4eₓ`, `r = 4e_y` y `q₀ = 3N/(8 eₓ e_y)`, mientras el triángulo quepa en la planta. Se comprueban cuatro posiciones, a 1e-10.
- Rectángulo girado 0,7 rad, −2,3 rad y 35°: los mismos valores.
- Planta en L, contra la integración por el punto medio escrita en la prueba (paso 2,5 mm, a 2e-5) y contra la integración exacta en dos rectángulos (a 1e-12). Casos: contacto completo, la muesca (fuera de la planta, dentro de la envolvente) y los dos brazos.
- Barrido de 600 cargas asimétricas, en un rectángulo y en la L, con puntos de momentos al azar. Las resultantes caen en cualquier lugar, cerca de un borde o cerca de un vértice, hasta `1e-6 √A`. El equilibrio se comprueba con una integración exacta independiente: cálculo cerrado en y, y Gauss de 3 puntos entre los quiebres en x. Peor desequilibrio medido: 4,8e-10 relativo a `N` y `N√A`; la prueba exige menos de 1e-8. Más de 300 casos tienen contacto parcial.
- Muy cerca del borde, a `δ = 1e-4`, `1e-6` y `1e-8` m: el bloque y la pirámide a 1e-6 y 1e-5. A ambos lados de `EDGE_TOLERANCE`: un lado da presión y el otro la respuesta sin equilibrio.
- Sin equilibrio: carga fuera, exactamente en un borde y en una esquina, `N = 0` y `N < 0`, y fuera de la envolvente de la L.
- Cortes: valores a mano con presión uniforme y lineal. La suma de los dos lados es `N` y la diferencia de momentos es `N d`, en rectángulo y en L, con rectas oblicuas. Un lado sin contacto da cero.
- Área efectiva en un rectángulo girado, `None` sin equilibrio y error en un polígono.
- Vuelco por borde, a mano, y la identidad de `resisting − overturning` en la L. Deslizamiento con coeficiente y con ángulo, con y sin pasivo. Flotación.
- Todos los errores: `ENG-E-0008` y `ENG-E-0010` de cada entrada.
- Tiempo por llamada en release (`cargo test --release -p engine-geo --test footing -- --ignored --nocapture`, en un orb compartido): rectángulo con contacto completo, 122 ns; L con contacto completo, 174 ns; barrido hasta el borde, 3,4 µs en el rectángulo y 4,1 µs en la L.

## 9. Límites

- Base rígida y terreno que solo empuja, sin rigidez ni plastificación del terreno. La presión es la de equilibrio, no la de un modelo de subrasante.
- La planta debe ser un polígono simple. No admite huecos ni plantas formadas por varios polígonos.
- Cerca del borde, los coeficientes `a, b, c` son enormes (hasta 1e23 Pa/m) y se cancelan al evaluarse. Conviene que los ejes de la planta estén cerca de la zapata. La sensibilidad a la posición de la resultante crece como el inverso de su distancia al borde.
- `at` y `Plane::pressure` no comprueban que el punto esté dentro de la planta.
- El área efectiva solo existe para rectángulos.
- La flotación supone el agua en toda la base y un solo nivel de apoyo.
- Los factores, los coeficientes y las áreas de adhesión los pone quien llama, y también el criterio de suficiencia.
