# Bitácora de sala limpia · ENG-SEC-007

- Ticket / PR: MAM-1055, diseño por capacidad de vigas, columnas y nudos de hormigón. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-23 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: `hinge`, `hinge_curve`, `capacity_shears` y `joints` de `concrete_design` en `engine-input/1`; `concrete_capacity_shears` y `concrete_joints` en `results/1`. Módulo `capacity` de `engine-design`.
- Fuentes permitidas usadas: `ENG-SEC-004.md` y `docs/AXES_CONVENTION.md`. No se abrió ninguna norma.
- Derivaciones propias: las de este documento, que son equilibrio.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-design/tests/capacity.rs`, `crates/engine-api/tests/concrete_capacity.rs` y `bindings/python/tests/`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Rótula

Es la sección con las curvas probables de sus materiales y sin factores de reducción. Con el axil del caso y la dirección de la flexión da su momento, la tracción `T` de las barras y la compresión `C = T − N`. Un factor opcional multiplica los tres.

## 2. Cortante de una fila de barras

Con una rótula en cada extremo y desplome hacia un lado, los dos extremos giran igual y la barra se dobla en doble curvatura. El cortante de las rótulas es `(M₁ + M₂)/L`, con `L` entre los extremos deformables. El de las cargas sale del análisis: a la pendiente del diagrama, `dM/dx`, se le quita `(M(L) − M(0))/L`, y queda la barra biapoyada. Por eso los momentos del análisis en los extremos no cuentan. Se comprueban los dos sentidos en todas las estaciones. Un extremo que gira libremente no tiene rótula.

## 3. Nudo

Si la estructura se mueve hacia `d`, con la vertical `u`, el nudo gira alrededor de `u × d`. Una barra que termina en el nudo le aplica `+M` en su primer extremo y `−M` en el segundo, según el convenio de fuerzas internas. Todas las vigas empujan el giro en un sentido y las columnas en el otro, lo que fija qué cara tracciona cada una. Una viga oblicua aporta la parte de su momento según ese eje; una paralela solo se torsiona y no cuenta.

El cociente suma resistencias sin factores de reducción, las de las columnas entre las de las vigas, en las caras del nudo. El menor de los dos sentidos y de todos los casos es el resultado.

## 4. Cortante del nudo

`V = Σ máx(T, C) − V_col`. Una viga empuja con su tracción arriba y la opuesta con su compresión arriba; tomar la mayor de cada una es seguro cuando hay axil, y exacto sin él. `V_col = ΣM / Σ(h/2)`, con inflexión en la mitad de cada columna y sin el momento que el cortante de la viga añade entre la cara y el eje, lo que deja `V_col` por debajo.

## 5. Comprobaciones

- Rótula con axil y armadura distinta en cada cara contra una bisección aparte de la profundidad comprimida: momento, tracción y compresión.
- Viga de dos barras con brazo rígido, armadura distinta en cada extremo y carga uniforme, a 1e-8. Un momento aplicado en el nudo no cambia el resultado. Con un extremo libre queda una sola rótula.
- Nudo con dos vigas y dos columnas en 3D: según la viga, a 45° y perpendicular. Pórtico plano en kN y m.

Con `hinge_moments` salen los momentos de cada rótula en los dos sentidos y con el axil de cada caso, no solo los del sentido que manda. La prueba los compara con la misma bisección.

## 6. Límites

- Las opciones de armadura se eligen con las fuerzas del análisis, no con estas.
- El cortante por capacidad no incluye torsión ni reduce el momento de una columna al que las vigas pueden darle.
- En una columna, el axil es el de cada caso pedido; hay que pedir los que dan el mayor momento.
- La altura de una columna es la de su barra en el modelo: conviene una por piso.
- Con espectro, cada barra toma su peor axil por separado.
- No comprueba el anclaje de las barras en el nudo.
