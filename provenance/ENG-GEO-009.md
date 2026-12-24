# Bitácora de sala limpia · ENG-GEO-009

- Ticket / PR: MAM-1055, asientos de zapatas superficiales y asiento diferencial. Sin PR.
- Autor: Amp, subagente · 2026-12-24 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: módulo `settlement` de `engine-geo` (`crates/engine-geo/src/settlement.rs` y `settlement/`).
- Fuentes permitidas usadas:
  - USACE EM 1110-1-1904, "Settlement Analysis", 30 sep 1990, https://www.publications.usace.army.mil/Portals/76/Publications/EngineerManuals/EM_1110-1-1904.pdf. La descarga directa dio "Access Denied"; se leyó por el lector web, que pierde las ecuaciones impresas como imagen. Se tomó: las ecuaciones 3-20 a 3-23 en palabras (Δe con Cc para suelo normalmente consolidado; con Cr hasta σ'p y Cc después para el preconsolidado; solo Cr, con σ'f en lugar de σ'p, si σ'f < σ'p; suma por estratos), págs. 3-28 a 3-35; el factor Iw = π/4 de la placa circular en la lista de símbolos (apéndice G); la superposición de cuatro esquinas para el centro, tabla C-1 y ecuación C-3, págs. C-2 a C-5. El ejemplo de la tabla 3-13 (pág. 3-49: e0 = 1,05, Cr = 0,078, σ'0 = 0,3 tsf, σ'f = 0,55 y 1,30 tsf, estrato de 20 ft) no se usa como prueba: con los datos legibles da 2,40 y 5,82 in, y el manual imprime 1,87 y 4,68 in como asiento final; el paso que explica la diferencia está en una ecuación que no se pudo leer.
  - FHWA NHI-06-088, "Soils and Foundations Reference Manual, Volume I", dic 2006, https://www.fhwa.dot.gov/engineering/geotech/pubs/nhi06088.pdf. Se tomó: ecuaciones 7-2 (normalmente consolidado) y 7-4 (preconsolidado que pasa σ'p), págs. 7-24 a 7-26, la suma por subcapas, y el ejemplo 7-3 (págs. 7-37 y 7-38) como prueba.
- Conocimiento general, no verificado en su fuente: la tensión y el desplazamiento de Boussinesq para una carga puntual, el disco rígido exacto `P (1 − ν²) / (2 a E)` (sí coincide con Iw = π/4 del manual), los valores de tabla 0,1752, 1,122, 0,561 y 1,53, y la aproximación de capas por diferencia de desplazamientos del semiespacio, que suele atribuirse a Steinbrenner.
- Derivaciones propias: las primitivas de §2 y la regla de subdivisión de §3; las primitivas se comprobaron contra integración numérica antes de escribir el código y en las pruebas.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica y numérica, en `crates/engine-geo/tests/settlement.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Problema

Zapatas rectangulares con presión uniforme sobre un plano, lados según `x` e `y`. Se pide el aumento de tensión vertical en cualquier punto, el asiento inmediato elástico, el asiento final de consolidación primaria por capas, el aporte de cada capa bajo cada zapata, y el asiento diferencial y la distorsión angular entre dos zapatas. Varias zapatas se suman. Unidades: m, N, Pa y 1/Pa; `z` es la profundidad bajo el plano cargado; compresión y asiento positivos hacia abajo.

## 2. Solución

**Tensión.** La carga puntual da `3 P z³ / (2π R⁵)`. Su integral sobre `[0, x] × [0, y]`, dividida por la presión, es

`F(x, y, z) = (1/2π) [atan2(xy, zR) + xyz/R · (1/(x² + z²) + 1/(y² + z²))]`, con `R² = x² + y² + z²`.

`F` es impar en `x` y en `y`, así que cualquier rectángulo, con el punto dentro o fuera, es `F(x₂, y₂) − F(x₁, y₂) − F(x₂, y₁) + F(x₁, y₁)` con las coordenadas medidas desde el punto. Las tablas escriben el ángulo como `atan(2mn√V / (V − m²n²))`, que salta π cuando `m²n² = V`, es decir, a poca profundidad bajo la esquina; ahí la fórmula impresa pierde un cuarto de la presión. `xy / (zR)` tiene el signo de `xy` y nunca cambia de rama. En `z = 0` el `atan2` da el límite desde abajo: la presión dentro, la mitad en un lado, un cuarto en una esquina y cero fuera.

**Desplazamiento.** La carga puntual da `w = P (1 + ν) / (2π E R) · [z²/R² + 2 (1 − ν)]`. Sobre `[0, x] × [0, y]`, `∫∫ z²/R³ = z atan2(xy, zR)` y `∫∫ 1/R = x asinh(y/√(x² + z²)) + y asinh(x/√(y² + z²)) − z atan2(xy, zR)`, ambas impares en `x` y en `y`. El asinh se escribe `signo(b) [ln(|b| + R) − ln √(a² + z²)]`, que queda finito cuando `a` y `z` tienden a cero. En la superficie queda `q (1 − ν²)/(π E) · [x asinh(y/x) + y asinh(x/y)]`: 1,122 en el centro de un cuadrado y 0,561 en la esquina.

**Capas sobre base rígida.** El asiento inmediato de cada capa es `w(techo) − w(base)` con el E y el ν de esa capa. Es la integral exacta de la deformación vertical del semiespacio homogéneo, con el efecto de Poisson. La aproximación está en las tensiones: no recoge la redistribución por el contraste de rigidez ni por la base rígida, que solo corta la deformación por debajo.

**Zapata rígida.** El disco rígido es exacto: `P (1 − ν²) / (2 a E)`, que con `q = P/(πa²)` y `B = 2a` es `q B (1 − ν²) (π/4) / E`, el Iw = π/4 del manual. Para un rectángulo se da el disco de igual área y fuerza: en el cuadrado, `(√π/2) q B (1 − ν²)/E = 0,886`, entre la esquina y el centro del flexible. Su error con lados desiguales no se cuantifica.

**Consolidación.** Con `σ'f = σ'0 + Δσ`, `ε = [Cr log₁₀(min(σ'f, σ'p)/σ'0) + Cc log₁₀(max(σ'f, σ'p)/σ'p)] / (1 + e0)`. Una sola expresión cubre los tres casos: normalmente consolidado (`σ'p = σ'0`), preconsolidado sin pasar `σ'p` y cruzándolo. Es la de las fuentes, pasada a deformación. Con mv, `ε = mv Δσ`. `σ'p` se da constante en la capa o como OCR ≥ 1; un `σ'p < σ'0` es un error, no un suelo subconsolidado. La descarga no se modela. El `σ'0` sale de un `StressProfile` en kPa, que se pasa a Pa en un único método.

**Enlace con la consolidación en el tiempo.** `consolidation` ya resuelve el tiempo con un Δσ uniforme y mv por capa. `LayerSettlement::volume_compressibility(Δσ)` da el mv equivalente `s / (h Δσ)`; por mil, en 1/kPa, ese módulo llega al mismo asiento final. Una prueba lo comprueba con su solver.

## 3. Subdivisión y su error

Cada capa compresible se integra con la regla del punto medio en `n` subcapas iguales, con `n = 8 h / b` redondeado a par y acotado entre 32 y 4096. `b` es el lado más corto de las zapatas. Justificación: Δσ cambia en una longitud del orden de `b`, y con ocho puntos en esa longitud el error de una función suave, `h² ε''/24` por unidad de profundidad, queda cerca del 0,1 %. Se informa `|S(n) − S(n/2)|` por capa. Para una función suave es el triple del error real, porque la regla es de segundo orden. Si `σ'0 = 0` en el techo de la capa, el logaritmo vuelve la regla de primer orden y la estimación es casi igual al error: un 98 % en la prueba, que admite hasta un 5 % de defecto. Partir una capa en otras más delgadas afina el resultado.

Medido en la prueba del ejemplo 7-3 integrado en profundidad: con el techo en `σ'0 = 0` y 32 subcapas, el error es del 0,56 % y se reduce a la mitad cada vez que se duplica `n`. Con el techo a 1 m, queda por debajo de 2e-4.

## 4. Comprobaciones

- Cuadrado: centro a `B/2` y esquina a `B` contra `(π/6 + 1/√3)/(2π) = 0,17522` a mano y contra integración numérica (Gauss–Legendre de cinco puntos en celdas, escrita en la prueba).
- Rectángulo: centro, esquina y un punto fuera, contra integración numérica a 1e-9.
- Cambio de rama: esquina de 2 m × 3 m, que cambia en `z = 1,532 m`. A 1,0 m, justo por encima y por debajo, y a 2,5 m, coincide con la integración numérica. La fórmula de tabla difiere exactamente en 1/4 por encima y nada por debajo. También un punto interior somero y tres exteriores.
- Superficie: q, q/2, q/4 y 0, continuos con `z = 1e-9`.
- Carga puntual en su eje a mano. Punto lejano: la zapata tiende a la carga puntual y la diferencia baja como `(tamaño/R)²`: cociente entre 3,8 y 4,2 al doblar la distancia.
- Superposición: un rectángulo partido en dos desiguales da la misma tensión y el mismo desplazamiento a 1e-12, también en la línea de corte en la superficie.
- Asiento elástico: centro y esquina del cuadrado, centro de L = 2B (1,532), y un punto fuera, a mano con logaritmos. El desplazamiento en profundidad coincide con la integración numérica de la solución puntual a 1e-8.
- Capas: una capa muy gruesa tiende al semiespacio, con la cola `P(1+ν)(3−2ν)/(2πEH)`. Partir una capa no cambia nada, doblar E reduce su parte a la mitad, y la base rígida reduce el asiento.
- Disco rígido a mano y con Iw = π/4. Rectángulo rígido estimado entre la esquina y el centro del flexible.
- Consolidación con valores a mano: normalmente consolidado, preconsolidado por debajo de σ'p, justo en σ'p y cruzándolo. A ambos lados de σ'p la deformación es continua, con pendiente Cr/(1+e0) por debajo y Cc/(1+e0) por encima. OCR = 4 equivale a σ'p = 4σ'0. También mv.
- FHWA NHI-06-088, ejemplo 7-3 (págs. 7-37 y 7-38): `10 ft · 0,5/2 · log₁₀(3000/600) = 1,7474 ft`. El manual imprime 1,75 ft = 21 in (0,53 m), redondeado a 0,01 ft y 0,01 m. Integrado en profundidad da 2,0733 ft: el valor a media capa del ejemplo queda un 16 % por debajo.
- Convergencia de la subdivisión y número de subcapas según la zapata más estrecha, con la estimación cubriendo el cambio al afinar.
- Dos zapatas desiguales: el asiento inmediato se superpone exactamente; la consolidación de A crece con B, aunque no se superpone porque no es lineal. El efecto de B en el centro de A en superficie se comprueba a mano. Las capas suman el total, y el diferencial y la distorsión salen de los totales y de la distancia.
- Cada error con su código: `ENG-E-0008` para valores no finitos o desbordamiento, `ENG-E-0010` para datos fuera de rango.

## 5. Límites

- Semiespacio elástico, homogéneo e isótropo para las tensiones, cargas en un plano y rectángulos alineados con los ejes. No hay rozamiento en la base, empotramiento ni rigidez de la zapata, salvo el disco rígido y la estimación rígida.
- Las capas usan las tensiones del semiespacio homogéneo; un contraste fuerte de rigidez o una base rígida somera las cambian.
- Consolidación unidimensional, solo asiento final y sin descarga. No hay compresión secundaria ni corrección por tensiones tridimensionales.
- El total suma el asiento inmediato y el de consolidación. Quien llama elige parámetros que no cuenten dos veces la misma compresión.
- Sin límites de asiento ni de distorsión, que pone cada norma.
- Muy lejos de una zapata, la resta de las cuatro esquinas pierde cifras: a unas 150 veces su tamaño la tensión aún coincide con la carga puntual a 2e-5. Un aumento casi nulo puede salir negativo por redondeo, y una capa compresible lo rechaza como descarga.
