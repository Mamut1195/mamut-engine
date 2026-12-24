# Bitácora de sala limpia · ENG-SEC-011

- Ticket / PR: MAM-1055, punzonamiento de losas y zapatas alrededor de una columna o pilote. Sin PR.
- Autor: Amp, subagente · 2026-12-24 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: módulo `punching` de `engine-design` (`crates/engine-design/src/punching.rs`, `punching/piece.rs`, `punching/stress.rs`).
- Fuentes permitidas usadas: ninguna externa; no se leyó ninguna URL. El perímetro de control a una distancia de las caras, la parte de él que tapan los huecos vistos desde el centro, el reparto lineal de la tensión por el momento con la fracción que lleva el cortante excéntrico, y la armadura que cosen las fisuras inclinadas son conocimiento general de libros de hormigón; no se verificaron en una fuente concreta. Las integrales de rectas y arcos, el traslado al centroide, los ejes principales y el equilibrio de la armadura son derivaciones propias.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica y por integración numérica, en `crates/engine-design/tests/punching.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Problema

Una columna o pilote empuja una losa, zapata o encepado con un cortante `V` y momentos `Mx`, `My`. Se pide la mecánica común a cualquier norma: el perímetro de control, lo que le quitan los bordes libres y los huecos, sus propiedades, la tensión tangencial sobre él y la que añade la armadura de punzonamiento. La distancia del perímetro, sus esquinas, qué huecos cuentan, el canto útil, la fracción de cada momento y la resistencia las da quien llama.

Ejes x, y en el plano de la losa y z normal. `V` es positivo si la columna empuja la losa hacia +z; los momentos son vectores por la regla de la mano derecha, respecto al centro de la columna. La tensión es positiva en el sentido de `V`. Con `V > 0`, un `Mx` positivo carga más el lado +y y un `My` positivo el lado −x.

## 2. Perímetro

- Rectángulo con esquinas redondeadas: el desplazamiento exacto a la distancia `d`, cuatro rectas y cuatro cuartos de arco con centro en las esquinas. Con esquinas rectas, el rectángulo crecido `d` por cada lado. Un círculo no tiene esquinas: ambas opciones dan el círculo de radio `D/2 + d`. Con `d = 0` sale el contorno de la columna. Centro y giro cualesquiera.
- Solo cuenta lo que queda estrictamente dentro del contorno de la losa, un polígono simple que puede ser cóncavo. Lo que cae sobre el contorno es el propio borde libre y no cuenta. Cada pieza se corta donde cruza las aristas del contorno y se conserva según su punto medio.
- Hacia un borde libre la superficie de rotura puede rodear la columna o salir al borde. El camino más corto al borde deja el perímetro donde este es paralelo a la normal del borde y sigue recto por ella. `to_edges` toma la parte del perímetro cuya normal exterior no apunta a ningún borde elegido (normal · n ≤ 0) y le añade los tramos rectos, desde el punto de tangencia hasta la recta del borde. Para dos bordes que forman una esquina, el tramo de cada borde sale del lado opuesto al otro borde. Después se recorta igual que el cerrado.
- Por qué el más corto: si el borde corta el perímetro cerrado, el tramo recto es más corto que el arco que sustituye (con el borde paralelo a una cara a `e < d`, el tramo mide `e` y el arco `d·asin(e/d) ≥ e`), así que manda. Si el borde está más lejos, el cerrado puede seguir siendo más corto. La rotura sigue el camino más débil, que con la misma tensión es el de menor longitud; `shortest` devuelve el menor entre el cerrado y los que van a cada conjunto de bordes que nombra quien llama. Con momentos, el más corto no es siempre el que da la mayor tensión; quien llama puede evaluar cada candidato.
- Huecos: cada polígono tapa, visto desde el centro de la columna, el sector entre sus dos tangentes. El sector se halla siguiendo el ángulo de los vértices de forma continua por las aristas, así sirve para huecos cóncavos; si el giro total no es cero, el hueco contiene el centro y es un error. Las piezas se cortan por las dos semirrectas y se descarta la parte cuyo punto medio cae en algún sector, de modo que los huecos solapados no se restan dos veces.
- Si no queda nada del perímetro, error `ENG-E-0010`.

## 3. Propiedades

Por unidad de canto, exactas. En una recta de `(x₀, y₀)` a `(x₁, y₁)` de longitud `l`: `∫x² = l(x₀² + x₀x₁ + x₁²)/3` y `∫xy = l(2x₀y₀ + x₀y₁ + x₁y₀ + 2x₁y₁)/6`. En un arco de centro `(cx, cy)`, radio `r` y ángulos `φ₀` a `φ₁`, con `Δ = φ₁ − φ₀`: `∫ds = rΔ`, `∫x = r(cxΔ + r Δsin)`, `∫y = r(cyΔ − r Δcos)`, `∫x² = r(cx²Δ + 2cx r Δsin + r²(Δ/2 + Δ(sin cos)/2))`, `∫y² = r(cy²Δ − 2cy r Δcos + r²(Δ/2 − Δ(sin cos)/2))`, `∫xy = r(cx cy Δ − cx r Δcos + cy r Δsin + r² Δ(sin²)/2)`. Se integran respecto al centro de la columna y se pasan al centroide con Steiner. `Ixx = ∫(y − yc)²`, `Iyy = ∫(x − xc)²`, `Ixy = ∫(x − xc)(y − yc)`. Los principales son `(Ixx + Iyy)/2 ± √(((Ixx − Iyy)/2)² + Ixy²)`, con el eje del mayor a `½·atan2(−Ixy, (Ixx − Iyy)/2)` de x.

## 4. Tensión

El cortante se traslada al centroide `G`: `MxG = Mx + V(cy − yG)`, `MyG = My − V(cx − xG)`. La parte que lleva el cortante excéntrico es `mx = γx MxG`, `my = γy MyG`, con las fracciones entre 0 y 1. La fuerza por unidad de longitud `v·d` en +z es estáticamente equivalente a la acción de la columna si `∫v d ds = V`, `∫(y − yG) v d ds = mx` y `−∫(x − xG) v d ds = my`. Con `v = V/(u d) + gx(x − xG) + gy(y − yG)` y `D = Ixx Iyy − Ixy²`:

`gx = −(mx Ixy + my Ixx)/(d D)`, `gy = (mx Iyy + my Ixy)/(d D)`.

Sin producto de inercia se reduce a `v = V/(ud) + mx y/(d Ixx) − my x/(d Iyy)`. El máximo y el mínimo están en los extremos de las piezas o donde un arco mira en la dirección de `±g`. Si `D` es nulo (todo en una recta) y hay momento, error.

El reparto plástico, de módulo uniforme a cada lado de una línea divisoria, exige buscar esa línea bajo cortante y dos momentos. No es simple, así que se dejó fuera.

## 5. Armadura

Pernos o cercos verticales con área `Asw` en una fila a lo largo de la longitud `u`, filas cada `s` hacia fuera y tensión de fluencia `fy`. Una fisura con la inclinación de la biela, `cot θ`, a través del canto `d` abarca `d cot θ` en planta y cruza `d cot θ / s` filas, repartidas. Su fuerza dividida por `u d` da `Asw fy cot θ / (s u)`: el canto se cancela. Es solo equilibrio; la fórmula de la resistencia con sus coeficientes la pone cada norma.

## 6. Comprobaciones

- Pilar cuadrado interior con esquinas rectas: longitud, `Ixx = Iyy = 2b³/3`, tensiones máxima y mínima en las esquinas opuestas.
- Pilar rectangular con esquinas redondeadas: momentos de inercia a mano (lados más cuartos de arco), gradiente y máximo en el arco donde la normal sigue al gradiente.
- Pilar circular con ambas opciones de esquina: `2πR`, `πR³` y máximo `V/(ud) + |m| R/(d πR³)`.
- Pilar de borde y de esquina con lados distintos y esquinas rectas: centroide, `Ixx`, `Iyy` e `Ixy` a mano; ejes principales con producto nulo. De esquina con esquinas redondeadas: integración numérica de la forma descrita a mano.
- Mismo caso girado 0,7 rad con losa y hueco: igual longitud, inercias principales y tensiones extremas, con el punto girado.
- Equilibrio por integración numérica sobre un pilar de esquina con hueco: devuelve `V` y las fracciones de los momentos a 1e-6.
- Huecos: uno, el mismo dos veces, dos solapados, uno que tapa una esquina, uno cóncavo y una cuña frente a un círculo.
- Losa cóncava con la esquina entrante dentro del perímetro.
- Borde libre en `e = d` por arriba y por abajo: a 1e-6 por encima cuenta todo; justo en el borde el lado no cuenta; por debajo, arcos cortados `2d·asin(e/d)`. En `e = (bx + πd)/2` el cerrado y el que va al borde miden lo mismo; a 1e-6 por cada lado `shortest` cambia de forma.
- Perímetro tapado del todo por huecos: error. Y cada error de datos.
- Mutaciones a mano: invertir el signo del traslado del cortante o aceptar puntos sobre el contorno hace fallar las pruebas.

## 7. Límites

- Solo columnas rectangulares y circulares; el perímetro es convexo antes de recortar.
- Cada tramo recto hacia el borde llega a la recta del borde elegido y luego se recorta por el contorno; en una losa cóncava, un tramo que sale y vuelve a entrar conservaría la parte que reentra.
- `shortest` compara longitudes, no tensiones.
- La fracción se aplica al momento en el centroide, que incluye el traslado del cortante.
- La armadura se supone vertical y repartida; no cuenta filas discretas ni barras inclinadas.
- Qué huecos y bordes están lo bastante cerca, la distancia del perímetro y la resistencia los decide quien llama.
