# Bitácora de sala limpia · ENG-ELM-017

- Ticket / PR: MAM-1055, rótulas plásticas P-My-Mz. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: `InteractionHinge` en `engine-laws`, `PlasticFrame3D::with_hinges` en `engine-elements-frame3d`; `model.hinges`, `hinge_i` y `hinge_j` en `engine-input/1`, y `hinges` de cada barra en `results/1`.
- Fuentes permitidas usadas: el código y las bitácoras de este repositorio. No se abrió ningún libro, artículo ni página externa. Que una rótula gire según la normal de su superficie es conocimiento general de plasticidad.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-elements-frame3d/tests/plastic.rs` y `crates/engine-api/tests/hinges.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Superficie y curva

Quien llama da, para varios axiles, la capacidad `cy(N)` y `cz(N)` de cada signo, y dos curvas de rotación y proporción de la capacidad. Con `m = (|My|/cy, |Mz|/cz)` la rótula cumple

`(myⁿ + mzⁿ)^(1/n) ≤ q(θ)`, `n > 1`.

Al girar, el incremento de rotación sigue la normal de esa superficie en el plano de los momentos: `Δθa = signo(Ma) · γ · ma^(n−1)/ca`. `q` es la media de las dos curvas, con peso `maⁿ`: con flexión en un solo eje es la curva de ese eje.

La curva se recorre con la mayor rotación plástica alcanzada, `√(θy² + θz²)`, más `repeated` veces lo girado dentro de ella. Con 0 la rótula sigue la envolvente; con 1 cada ciclo gasta la curva completa.

El axil mueve la superficie, pero no hay alargamiento plástico: la normal se toma solo en el plano de los momentos. Un axil que varía cambia la capacidad de inmediato.

## 2. Solución

Con los momentos de prueba elásticos, cada `m` sale de `m + γ·g·m^(n−1) = m_prueba`, y `γ` de una sola ecuación: la longitud `ℓ = (myⁿ + mzⁿ)^(1/n)` es igual a `q`. Se busca con Newton desde la `γ` que anularía los dos momentos, sobre `1/q − 1/ℓ`, porque `1/ℓ` es casi recta en `γ` también lejos de la superficie (con `n = 2` y la misma `g` en los dos ejes lo es del todo). La búsqueda guarda siempre un `γ` corto y uno largo; si el paso de Newton sale de ellos, toma la cuerda entre ambos, y la mitad si la cuerda se repite.

Las derivadas son las exactas de esas ecuaciones, en un solo sitio, para la búsqueda y para la tangente. Con `w = mⁿ`, `W = Σw` y `b = (n−1)·m^(n−2)`: `∂m/∂m_prueba = 1/(1 + γ·g·b)`, `dℓ = ℓ/W · Σ m^(n−1)·dm` y `dq = Σ[n·m^(n−1)·dm·(qa − q) + w·qa′·ds]/W`, con `s` la rotación que recorre la curva. Cada punto pide una potencia por eje y otra para `ℓ`; con exponente 1 o 2 son productos. Si `my + mz` no pasa de la menor `q`, la rótula no gira y no hace falta ninguna: `ℓ ≤ my + mz`.

**Más de una solución.** Si al girar la normal se inclina hacia un eje que se debilita, varias `γ` pueden dejar los momentos en la superficie. Ocurre en 16 de 200 000 rótulas al azar con giros de hasta 0,05 rad en un paso; las tres soluciones de cada una se hallaron aparte en Python. La búsqueda viene desde el extremo largo y suele dar la más girada, como antes de este cambio. En una barra entera pasa lo mismo cuando una rótula queda justo en la superficie: en 48 000 pasos al azar de barras que fluyen, descargan y bajan por su curva, 84 cambian más de 1e-6 con esta versión, y 80 con la anterior si su historia se mueve 3e-16. Con pasos diez veces menores son 244 y 216 de 72 000, y no convergen 36, frente a 24 con la versión anterior: acortar el paso no lo quita, porque el redondeo decide entre equilibrios que existen todos.

La rótula necesita una rigidez elástica en serie, diez veces `6EI/L` o la mayor bajada de su curva. Ese giro elástico se resta de forma exacta en las ecuaciones de la barra, así que la rótula no añade flexibilidad: antes de plastificar la barra es la elástica.

La tangente de la barra lleva entre axil y giros solo la derivada del axil respecto a los giros, que sin fibras y en primer orden es cero. La derivada de los momentos respecto al axil queda fuera, porque haría la matriz no simétrica; quien itera la recupera (`Element::symmetrized`).

Las deformaciones se eliminan por grupos que solo se ven entre sí a través de los esfuerzos de los extremos, antes de resolver los cinco esfuerzos y las rótulas: 9 ecuaciones en vez de 30. Con fibras, cada sección es un grupo en primer orden; en segundo, la flecha junta las cinco de dentro. Si a un grupo no le queda rigidez, las 30 van juntas con pivote parcial.

**Modos de una barra elástica.** En segundo orden, la curvatura `κ` de las cinco secciones interiores cumple `(g·I + P·W⁻¹S)·κ = momentos`, con los pesos `W` y la matriz `S = ∫w′w′` de la cuadratura, que no dependen de la barra. Los modos `S·φ = λ·W·φ` la hacen diagonal: la ecuación de cada modo es `(g + P·λ)·y = momento del modo`, sola. Son las mismas ecuaciones en otras incógnitas, no una aproximación: cada deformación es un grupo de una, y no se resuelve ningún sistema de 5 × 5. La historia sigue guardando las curvaturas de las secciones.

`Element::hinge_work` da el trabajo de las rótulas entre dos historias aceptadas: la media de los momentos de ambas por el cambio de sus rotaciones plásticas. Los momentos salen de los esfuerzos que la historia ya guarda, sin resolver la barra otra vez. El motivo está en `ENG-ANL-017`, sección 4.

## 3. Comprobaciones

- Superficie con exponente 1,6 y axil entre puntos; curva con subida y bajada; derivadas contra diferencias finitas.
- Barra con dos rótulas: elástica igual a `frame3d.euler_elastic`, y mecanismo con `V = (M1 + M2)/L`.
- **Columna con 300 kN y una fuerza oblicua**, segundo orden, cuatro sentidos y dos sistemas de unidades: `H·L + P·Δ` en cada plano es el momento de la rótula a 1e-3, y los dos momentos están en la elipse de `N = −300 kN`, con capacidades distintas por signo y la curva en su bajada, a 1e-3.

- Trabajo de una rótula bajo momento uniforme, en los dos ejes y sentidos, contra cuentas a mano: las de `ENG-ANL-017`, sección 5.

## 4. Rapidez

Edificio de 5 pisos, 145 barras con 194 rótulas, segundo orden, amortiguadores y suelo que se levanta. 300 pasos, WASM en Node sobre el mismo procesador.

| Parte, s con el perfilador (registro sintético) | Antes | Ahora |
|---|---|---|
| Total | 25,6 | 9,8 |
| Barras: respuesta y tangente | 19,4 | 4,8 |
| – de ellas, resolver sus ecuaciones | 16,4 | 2,8 |
| – de ellas, rótulas | 9,4 | 0,7 |
| Factorización del edificio | 1,3 | 1,2 |

| Mínimo de 3, s | WASM antes | WASM ahora | Nativo antes | Nativo ahora |
|---|---|---|---|---|
| El Centro, 300 pasos | 19,4 | 7,4 | 13,7 | 6,1 |
| Registro sintético más fuerte, 300 pasos | 24,5 | 8,1 | 17,3 | 6,7 |

El Centro completo, 2688 pasos, una sola medida en WASM: de 207,5 a 81,2 s.

La respuesta es la misma salvo el redondeo y la tolerancia de la iteración global, 1e-8 de la fuerza: la mayor diferencia relativa, con cada magnitud entre su mayor valor, es 1,8e-9 en El Centro completo (2688 pasos), en la aceleración de giro de un nudo, y 8,0e-10 en los ejemplos con rótulas. La base de la comparación es `9f96ed0d`.

## 5. Amortiguamiento de la parte elástica

Desde 2027-01-01, `PlasticFrame3D::with_damping` y `elastic_part` de `part_damping`.

Un amortiguamiento `a·K` por la velocidad de los nudos cuenta el giro plástico de las rótulas. Con una velocidad plástica `θ̇p`, el nudo recibe `a·K·θ̇p` además de la resistencia, y la base pasa de `Mp/h`.

La barra es aquí un sólido de Kelvin y Voigt en serie con sus rótulas: `M = K e + a K ė`, con `e = θ − θp`. La rótula no distingue quién le da el momento, así que su superficie limita la suma. Mientras no gira, `ė = θ̇` y es el amortiguamiento de antes.

En un paso `h`, con la velocidad `v` de la regla de integración, `ė = v − Δθp/h`. `θp` es incógnita de la barra, así que el término entra en sus ecuaciones: en la de cada rótula, en el axil que mueve su superficie y en el giro elástico de la rótula, que no es de la barra. La tangente lleva `∂/∂u` y `∂/∂v · ∂v/∂u`. Quien integra ya tiene la matriz `aK` en la ecuación del movimiento; el elemento solo da lo que los giros plásticos le quitan. La historia guarda los cinco esfuerzos del amortiguamiento para leer después el momento que siente la rótula.

El trabajo del amortiguamiento en la rótula, `½(Md + Md')·Δθp`, es de la rótula: pasa de `damped` a `strain`. Así `strain − hinge_energy` sigue siendo lo recuperable, y `damped`, lo que disipa el amortiguador.

- Derivadas de la fuerza con los dos órdenes, rótulas desiguales que bajan, axil y cargas de tramo, contra diferencias centradas, a 1e-5.
- **Mástil** de 3 m, 500 kN arriba, `EI = 4·10⁴ kN·m²`, rótula de 300 kN·m y 5 % de amortiguamiento, con un seno de 6 m/s². El momento del pie, `m·a·H` con la aceleración del nudo, llega a 300 kN·m y no pasa a 1e-5; con el amortiguamiento de toda la barra pasa más del 5 %. El desplazamiento coincide en cada instante con un Runge-Kutta propio de la ecuación de arriba, a menos de 3e-3 de su máximo.
- Sin plastificar, igual al amortiguamiento de toda la barra, a 1e-7.

## 6. Límites

- Con P-Delta, un pórtico sin arriostrar puede caer hacia un lado cuando la rótula de una columna fluye. En el de `pushover-hinges`, con el nudo 3 libre en Y y una fuerza (1; 0,3), la base fluye a 8,5 mm y la columna queda con 88 kN/m de su rótula contra 187 kN/m de `P/L`: el nudo se mueve 104 mm en Y mientras el control avanza hasta 10 mm en X, y la curva acaba ahí. Es el equilibrio real; el control debe seguir el movimiento que crece.
- Sin alargamiento plástico ni rótulas de cortante. El axil máximo no es un límite: fuera de la tabla vale el último punto.
- Los momentos de la superficie son simétricos en forma, aunque la capacidad cambie con el signo de cada momento.
- Las curvas bajan sin depender de la malla porque la rótula no tiene longitud; quien llama las da para toda la zona que se daña.
- Solo en barras del espacio. En el plano, `frame2d.fiber`.
- `elastic_part` no existe para fibras: su parte elástica cambia en cada punto al fluir o fisurarse, y separarla pide una ley viscosa para cada material, que es un dato que nadie da.
