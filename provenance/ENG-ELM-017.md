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

Con los momentos de prueba elásticos, cada `m` sale de `m + γ·g·m^(n−1) = m_prueba`, y `γ` de una sola ecuación, por falsa posición con extremos que acotan la solución. Las derivadas respecto al giro y al axil salen de derivar esas ecuaciones.

La rótula necesita una rigidez elástica en serie, diez veces `6EI/L` o la mayor bajada de su curva. Ese giro elástico se resta de forma exacta en las ecuaciones de la barra, así que la rótula no añade flexibilidad: antes de plastificar la barra es la elástica.

La tangente de la barra lleva entre axil y giros solo la derivada del axil respecto a los giros, que sin fibras y en primer orden es cero. La derivada de los momentos respecto al axil queda fuera, porque haría la matriz no simétrica; quien itera la recupera (`Element::symmetrized`).

En primer orden, las tres deformaciones de cada sección se eliminan por bloques antes de resolver los cinco esfuerzos y las rótulas: 9 ecuaciones en vez de 30.

`Element::hinge_work` da el trabajo de las rótulas entre dos historias aceptadas: la media de los momentos de ambas por el cambio de sus rotaciones plásticas. Los momentos salen de los esfuerzos que la historia ya guarda, sin resolver la barra otra vez. El motivo está en `ENG-ANL-017`, sección 4.

## 3. Comprobaciones

- Superficie con exponente 1,6 y axil entre puntos; curva con subida y bajada; derivadas contra diferencias finitas.
- Barra con dos rótulas: elástica igual a `frame3d.euler_elastic`, y mecanismo con `V = (M1 + M2)/L`.
- **Columna con 300 kN y una fuerza oblicua**, segundo orden, cuatro sentidos y dos sistemas de unidades: `H·L + P·Δ` en cada plano es el momento de la rótula a 1e-3, y los dos momentos están en la elipse de `N = −300 kN`, con capacidades distintas por signo y la curva en su bajada, a 1e-3.

- Trabajo de una rótula bajo momento uniforme, en los dos ejes y sentidos, contra cuentas a mano: las de `ENG-ANL-017`, sección 5.

## 4. Límites

- Con P-Delta, un pórtico sin arriostrar puede caer hacia un lado cuando la rótula de una columna fluye. En el de `pushover-hinges`, con el nudo 3 libre en Y y una fuerza (1; 0,3), la base fluye a 8,5 mm y la columna queda con 88 kN/m de su rótula contra 187 kN/m de `P/L`: el nudo se mueve 104 mm en Y mientras el control avanza hasta 10 mm en X, y la curva acaba ahí. Es el equilibrio real; el control debe seguir el movimiento que crece.
- Sin alargamiento plástico ni rótulas de cortante. El axil máximo no es un límite: fuera de la tabla vale el último punto.
- Los momentos de la superficie son simétricos en forma, aunque la capacidad cambie con el signo de cada momento.
- Las curvas bajan sin depender de la malla porque la rótula no tiene longitud; quien llama las da para toda la zona que se daña.
- Solo en barras del espacio. En el plano, `frame2d.fiber`.
