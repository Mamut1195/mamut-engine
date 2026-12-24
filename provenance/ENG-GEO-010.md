# Bitácora de sala limpia · ENG-GEO-010

- Ticket / PR: MAM-1055, zapatas unidas al análisis. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-24 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: `foundations` y `footings` de `concrete_design` en `engine-input/1`; `footings` y `concrete_footings` en `results/1`; `Structure::foundations` en Rust y Python.
- Fuentes permitidas usadas: ninguna externa nueva. La presión, la capacidad y los asientos son los de ENG-GEO-007, ENG-GEO-008 y ENG-GEO-009; las secciones, los de ENG-SEC-004; el punzonamiento, el de ENG-SEC-011.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-api/tests/foundations.rs` y `bindings/python/tests/test_structure.py`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Problema

Un apoyo da las reacciones `R` y `M` en un nudo. Debajo hay una zapata rígida rectangular. Se buscan la presión del suelo que la equilibra, su seguridad y las fuerzas en su hormigón.

## 2. De la reacción a la base

El nudo está en la cara superior. La columna da a la zapata `−R` y `−M`. Con canto `t` y fuerza horizontal `H`, los momentos en la base son `Mx − t Hy` y `My + t Hx`, en los ejes de la zapata. El peso `W`, con el factor de su caso, y el agua `U = u A` actúan en el centro. El suelo equilibra `N + W − U`.

Un espectro da extremos que no actúan a la vez. Se prueban las 32 combinaciones de los extremos de `Fx, Fy, Fz, Mx, My`. Mientras toda la base toca, la presión en cada punto y los momentos son lineales en las fuerzas, así que su máximo está en una de esas combinaciones. Con la base despegada, y en la capacidad portante, no está demostrado que lo esté.

## 3. Suelo

- Vuelco: por cada borde, cada acción suma por separado al lado que vuelca o al que sujeta.
- Deslizamiento: roce por la fuerza normal, adhesión por el área en contacto y empuje pasivo dado.
- Capacidad: la carga vertical frente a `q_últ` por el área efectiva `B′ L′`. El lado menor es el ancho. Hansen y Vesic no tienen solución si la zapata desliza antes; ese caso va a `unstable`. `hansen` usa la fórmula general de ENG-GEO-012, con `L` el lado mayor, y admite la fuerza horizontal en cualquier dirección. `local_shear` o `rigidity` reducen la resistencia por rotura local, y `seismic`, la de la arena por la inercia del suelo en los casos que nombra.
- Asiento: la presión que asienta es la media menos la tensión que el suelo ya soportaba, y nunca negativa. Todas las zapatas cuentan en el centro de cada una. La distorsión es la diferencia de asientos entre la distancia de centros.

## 4. Hormigón

La parte de la zapata más allá de una línea paralela a la cara de la columna está en equilibrio como un voladizo: presión del suelo hacia arriba, menos el peso repartido y más el agua. Su momento en la cara y su cortante a la distancia dada se dividen entre el ancho. Una columna redonda se cambia por el cuadrado inscrito, que da más momento.

**Tracción del cortante.** Con `shear_tension`, las barras de la cara que estira el momento llevan `M(x)/z + V(x) cot θ / 2`. En la cara de la columna las bielas salen en abanico de ella y basta `M/z`; por eso la suma se comprueba solo a la distancia `d` donde se compara el cortante. Si el cortante no crece hacia fuera, `M(cara) ≥ M(d) + V(d) d`, así que con `d ≥ z cot θ / 2` manda siempre el momento de la cara. La cara opuesta no se comprueba con esa tracción: las bielas suben hacia la columna y la comprimen.

**Franja.** Con `bands`, las barras de una franja centrada en la columna llevan todo el momento de la zapata: el momento por metro se multiplica por el ancho de la zapata entre el de la franja que cae dentro de ella. La tracción del cortante se multiplica igual. Fuera de la franja no se cuenta con ninguna barra.

En el punzonamiento se equilibra la parte de dentro del perímetro: por él pasa lo que da la columna menos la presión de dentro. Los arcos se cortan con cuerdas interiores, que descuentan de menos. El perímetro siempre rodea la columna y los bordes solo lo recortan, porque en una zapata el suelo empuja también junto al borde.

## 5. Comprobaciones

- Presión, vuelco, deslizamiento y capacidad con la zapata girada 90° y descentrada, contra las fórmulas a mano. Error menor que 1e-7.
- Asientos de dos zapatas vecinas contra la suma de capas finas (20 000 rebanadas).
- Momento, cortante y punzonamiento contra la integral de la presión lineal, en SI y en kN-m.
- Contacto parcial con las dos caras traccionadas: triángulo de presiones a mano.
- Tracción del cortante con el equilibrio del bloque de tensiones resuelto en la prueba, a distancia 0, donde manda, y a 0,43 m, donde no; y franja con el momento multiplicado a mano.
- Espectro en dos direcciones: presión en la esquina contra la suma de los extremos.

## 6. Límites

- Zapatas rígidas, rectangulares y con una sola columna. Faltan las combinadas, las corridas y las vigas de amarre.
- El momento se reparte por igual en el ancho de las barras, entero o en su franja.
- Capacidad de un solo suelo, sin estratos, sismo ni rotura local.
- Los apoyos del análisis no se mueven con el asiento.
