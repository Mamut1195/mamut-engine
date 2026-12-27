# Bitácora de sala limpia · ENG-ANC-001

- Ticket / PR: MAM-1055, anclajes en hormigón y cortante de la placa base. Sin PR.
- Autor: Amp, subagente · 2026-12-27.
- Rol: implementador.
- Contrato implementado: módulo `anchorage` de `engine-connections` y `Tee::under`; en `engine-input/1`, `friction`, `lugs`, `concrete` y `anchorage` de `connections.base_plates`, y `shear` y `prying` de sus `anchors`; en `results/1`, `base_shear`, `anchor_forces`, y `anchors` y `body` de `limits`. `connection_design` los usa igual. El contacto, los grupos y la T son los de ENG-CNX-001, sin cambios.
- Fuentes permitidas usadas: las de la tabla.
- Derivaciones propias: las de las secciones 1 a 5.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: `crates/engine-connections/tests/anchorage.rs`, con ejemplos publicados y cuentas a mano; `crates/engine-api/tests/base_plate_anchorage.rs` y `connection_design.rs`, la conexión.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket." De `mamut-steel-connections` se leyó `app/src/base-plate.ts`, por encargo, para saber qué datos tiene su unión `base_plate`; no calcula ninguna resistencia.
- Revisor de sala limpia: PENDING.

| Fuente | Qué se leyó y qué se tomó |
| --- | --- |
| *Anchorage to Concrete and Base Plate Design*, curso CIV-135 de engineering-pdh.com, <https://img1.wsimg.com/blobby/go/171bf1ea-2f54-4a52-aa0f-8ced4d433103/downloads/d4545791-2440-4ca2-b5c3-6c2488198c6e/CIV-135%20(COURSE%20%26%20EXAM).pdf>, los ejemplos citados y las secciones 5.5, 5.6, 6.5, 7.1 y 8.5 | Ejemplos 1, 2, 3, 3A, 5, 5A, 8 y 13; forma de las leyes, filas en cortante e interacción |
| AISC, *Design Guide 1*, 3.ª ed., <https://welovesteelconstruction.ssi-steel.com/wp-content/uploads/2024/10/Design_Guide_01__Base_Plate_and_Anchor_Rod_Design_3rd-Edition.pdf>, por extractos | Ejemplo 4.7-5 (llave) y brazo y momento del 4.7-6 (flexión del anclaje); el par de la llave vuelve a la placa |

Son conocimiento general, sin leer en su fuente: el método de la capacidad del hormigón, la forma de sus factores en ACI 318 y EN 1992-4, y la regla de los miembros estrechos. No se consultó el texto de esas normas. Ningún coeficiente suyo está en el motor: los de las pruebas y el ejemplo entran como datos.

## 1. Áreas proyectadas

El cono de un anclaje se proyecta en un cuadrado de semilado `a = spread · h`. El área de un grupo es la unión de los cuadrados cortada por el contorno. Se corta en franjas entre los lados de los cuadrados; en cada una, los intervalos en `y` se unen y el polígono se recorta con cada rectángulo. Es exacta para cualquier contorno, también cóncavo. Los anclajes con fuerza cuyos cuadrados se solapan forman un grupo; los demás se comprueban aparte.

En un borde, el cuerpo sale del anclaje con pendiente `spread` hacia los dos lados y hacia abajo. Su ancho en la cara se obtiene recortando el contorno con los dos rayos y la recta del lado, así que una esquina recta corta a su distancia y un chaflán no corta el cuerpo a su propia longitud. El área es la unión de esos anchos por `min(spread · c, espesor)`.

## 2. Resistencia de un cuerpo

```text
R = único · A/A₀ · ψec · ψed · ψsp · ψh
ψec = Π 1/(1 + eᵢ/a)         ψed = f₀ + (1 − f₀) · min(1, c/a)
ψsp = max(c, a)/c_sp si c < c_sp            ψh = max(1, a/espesor)ⁿ
```

`e` va del centro de los anclajes que resisten a la resultante de sus fuerzas. `1/(1 + e/a)` es el `1/(1 + 2e/s_cr)` habitual, con `s_cr = 2a`. `único` es una ley de potencias con coeficiente y exponentes de quien llama, en N, m y Pa. De N, mm y MPa, `k` pasa a `k · 10^(3e − 6s)`.

| Límite | `a` | `único` |
| --- | --- | --- |
| Cono en tracción | `spread · h` | `k fˢ hᵉ` |
| Adherencia | distancia dada | `τ π d h` |
| Lateral | `spread · c` | `k fˢ cᵉ A_bᵃ` |
| Borde | `spread · c` | la menor de `k fˢ cᵉ lˡ dᵈ` |
| Cabeceo | la del cono y la de la adherencia, con los cortantes por carga | `k_cp` veces la suya, sin su factor |

Con `clipped = false` el lateral no pierde área en la esquina y `edge_factor = 0,25` reproduce `(1 + c₂/c₁)/4`; con `true`, las esquinas, la superficie y el fondo cortan el cuadrado.

**Filas en cortante.** La superficie que nace en una fila contiene a los anclajes que tiene delante, y su cortante también la empuja. Con `each`, cada fila lleva el suyo y el de los de delante: es el reparto por casos 1 y 2 del ejemplo 5A. Con `nearest`, la primera lleva todo. En cada lado cuenta `√(V⊥² + (V∥/f)²)` por anclaje, y lo que se aleja del borde vale cero. La suma de tamaños no es menor que el tamaño de la suma, así que con torsión queda del lado seguro.

**Miembros estrechos.** Con tres o más bordes dentro del cono, la profundidad baja a `max(c_max, s/2)/spread`. Con cuatro bordes la resistencia sube, porque `A` ya no crece y `h^e/A₀` baja; con tres puede bajar. Por eso `narrow` es obligatorio y no tiene un valor seguro por defecto.

## 3. Reparto del cortante

El rozamiento toma `min(V, μC, τA)` en la recta del cortante. De lo que queda, cada llave toma su parte en su dirección, y los anclajes el resto, con el momento en z, como placa rígida sobre muelles. La reacción en una llave actúa a `brazo = top + presionado/2` bajo la placa y añade el par `(−brazo · Fy, brazo · Fx)`. Ese par cambia `C` y con ella el rozamiento: se itera hasta que el par cambia menos de 10⁻¹¹. La derivada de la iteración es del orden de `μ · parte · brazo/z`, que suele ser mucho menor que 1; es una estimación, no una demostración. Si no se asienta, la acción queda en `unstable`.

## 4. Barra y palanca

Con separación o arandela soldada, `M = V · arm / restraint`. La flexión consume tracción: `((T/T_R + M/M_R)ᵉ + (V/V_R)ᵉ)^(1/e)`.

La placa junto a un anclaje es media T con su tracción como carga. `Tee::under` da la palanca mínima, `(T · m − M_alma)/n`, y pasada la resistencia la detiene en `M_perno/n`: el uso ya es mayor que 1 y la fuerza sigue siendo finita. Esa tracción con palanca entra en todos los límites del acero y del hormigón. Sin longitudes dadas se usan las de `HeldBolt` con apoyo detrás, repartidas por igual en las dos líneas. Los anclajes con palanca salen de la comparación `plate`, que si no los contaría como voladizo sin ella.

## 5. Interacción

`((n^e + v^e)/límite)^(1/e)` con la mayor parte de tracción y la mayor de cortante. Es menor o igual que 1 en los mismos casos que `n^e + v^e ≤ límite` y crece en proporción a la carga. No se compara si una de las dos no pasa de `ignored`.

## 6. Comprobaciones

| Qué | Contra qué | Diferencia |
| --- | --- | --- |
| Cono junto a un borde y extracción | Ejemplo 1: 13 430 y 20 415 lb | Menos de 10⁻⁴ y 10⁻³ |
| Grupo de cuatro con excentricidad y borde | Ejemplo 2: 962,5 in² y 27 491 lb | Área, redondeo; menos de 10⁻³ |
| Cono con exponente 5/3 y lateral | Ejemplo 3: 51 058 y 59 224 lb | Menos de 10⁻⁴ y 10⁻³ |
| Lateral de dos anclajes | Ejemplo 3A: 33 812 lb | Menos de 10⁻³ |
| Borde junto a una esquina en losa delgada, y cabeceo | Ejemplo 5: 3 764 y 18 700 lb | Menos de 10⁻³ |
| Dos filas | Ejemplo 5A: 4 455 y 14 536 lb | Menos de 10⁻³ |
| Adherencia | Ejemplo 8: 12 490 lb | Menos de 10⁻³ |
| Llave: presión, momento, área y borde | *Design Guide 1*, 4.7-5: 109 kip antes del factor, 75 kip·in, 1 210 in², 26,1 kip | Menos de 3·10⁻³ |
| Llave: presión y momento | Ejemplo 13: 132,6 kip y 300 kip·in | Redondeo |
| Flexión del anclaje | *Design Guide 1*, 4.7-6: 5,64 kip·in | Menos de 10⁻³ |
| Unión de cinco cuadrados en un contorno en L con un lado inclinado | Recuento de 9 millones de celdas | Menos de 3·10⁻⁴, el error del recuento |
| Reparto con rozamiento, llave descentrada y anclajes desiguales | Equilibrio de fuerzas y momentos | Menos de 10⁻⁶ |
| Placa con palanca, cono, extracción, borde, cabeceo e interacción; placa con rozamiento, llave y soldaduras | Cuentas a mano en SI | Menos de 10⁻⁹ |
| Palanca con longitudes por líneas de rotura | `4 √(3 + 4 e/m)` | Menos de 10⁻⁴, el paso de la búsqueda |
| `connection_design`: sección y reacción | `connections` con las fuerzas copiadas a mano | Menos de 10⁻⁹ |

## 7. Límites

- Sin armadura de anclaje, distancias mínimas, carga sostenida ni resistencia sísmica: son tablas o factores de quien llama. Una armadura que tome toda la carga se expresa dejando fuera el cono o el borde que sustituye.
- Los factores que en una norma dependen del axil, como el de la presión en la llave, los da quien llama en `bearing_stress`.
- Todos los anclajes tienen una profundidad. Los cuadrados siguen los ejes de la placa: con un grupo girado, los ejes de la placa se eligen a lo largo de sus filas.
- Los anclajes no toman compresión. En una placa sobre tuercas sin mortero hay que comprobarla aparte.
- En esquinas no rectas la distancia lateral se mide a lo largo del lado; ninguna norma la define. En un contorno muy cóncavo, un cuerpo puede contar hormigón que está al otro lado de una entrante.
- El factor de grupo de EN 1992-4 para lateral y adherencia, que sube la resistencia, no está: queda del lado seguro. En ACI 318 la esquina del lateral es solo para un anclaje; en un grupo aquí también cuenta.
- La torsión en z necesita anclajes con `shear`. Una llave no la toma.
- La interacción del acero es la de exponente. La de AISC, lineal con meseta, no se reproduce: con exponente 1 queda del lado seguro.
