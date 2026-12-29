# Bitácora de sala limpia · ENG-LA-008-DISPERSO

- Ticket / PR: MAM-67 (solver disperso, opción A) y MAM-1056 (perfil de la ruta densa). Sin PR todavía.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-22 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: ruta dispersa de `LinAlgBackend` en `ReferenceBackend`. No cambia `element/1`, `system/1`, `engine-input/1` ni `results/1`.
- Fuentes permitidas usadas: `docs/design/MAM-67-solver-disperso.md`, `docs/DETERMINISM.md`, `docs/CLEAN_ROOM.md` y el código propio de `engine-linalg`. No se abrió ningún libro, artículo ni página externa.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate.
- Validación: analítica, en `crates/engine-linalg/tests/sparse_solver.rs`.
- Comparación con oráculo: no. Esta sesión no instaló ni ejecutó OpenSees, Frame3DD ni Stabileo, y no vio sus salidas. Las metas de velocidad son las que ya publica el diseño de MAM-67.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Factorización por bloques

Se escala `B = S A S` con la misma regla iterativa del backend denso y se divide por su entrada mayor. Se busca `B = Pᵀ L D Lᵀ P` con L triangular de diagonal unidad.

**Eliminación.** Si se elimina la incógnita p con pivote d, el resto queda `B_rr − b_r b_rᵀ / d`. Aparecen entradas nuevas solo entre vecinos de p. En términos de grafo, eliminar p une entre sí a todos sus vecinos.

**Grupos.** Dos incógnitas con el mismo vecindario cerrado siguen siendo intercambiables tras cualquier eliminación. Los GDL de un nudo cumplen esto, así que el orden se decide sobre grupos.

**Orden.** Se elimina el grupo cuyo vecindario suma menos incógnitas, con el índice menor en los empates. Es el grado mínimo exacto. El diseño nombra la variante aproximada; la exacta sobre filas de bits basta (1,5 s de 17 s con 10 000 nudos) y no necesita la cita pendiente.

**Árbol.** La estructura de p, sin su primer miembro q, está contenida en la de q, porque al eliminar p todos sus vecinos quedan unidos a q. Por eso lo que p aporta al resto pasa solo por q, su padre. Se renumera para que cada subárbol sea consecutivo. Si la estructura de p es exactamente q más la estructura de q, ambos comparten bloque.

**Frente.** Cada bloque de ancho w reúne en una matriz densa pequeña sus entradas originales y los complementos de Schur de sus hijos. Con `U = L D`, las filas se resuelven en orden: `u_ic = b_ic − Σ_{j<c} u_ij l_cj`, `d_c = u_cc`, `l_ic = u_ic / d_c`. El resto se actualiza con `b_ij ← b_ij − Σ_c u_ic l_jc`.

## 2. Cuándo se acepta un factor sin intercambios

No se altera ningún pivote. El error de la factorización sin intercambios está acotado por ε por un factor del orden de n por `g = max_i Σ_k l_ik² |d_k|`. Si B es definida positiva, esa suma es `b_ii ≤ 1`, así que g no crece.

Para resolver se exige `g ≤ 100`. Si g es mayor, o un pivote cae bajo `64 ε n`, se usa la ruta densa con pivotes 1×1 y 2×2, que ya emite el diagnóstico de mecanismo con nudo y GDL.

**Esto se aparta del diseño.** El diseño pide que el error de la ruta dispersa se propague, sin segundo intento denso. Aquí se conserva ese segundo intento porque mantiene los diagnósticos actuales. La decisión 8 del apartado 11 del diseño lo aprueba. Con más de 2 048 GDL libres cambia el criterio (apartado 9).

Cada solución lleva un paso de refinamiento: `x ← x + B⁻¹(b − Bx)`.

## 3. Modos más bajos

Con K definida positiva, `K⁻¹M` es autoadjunto en el producto interno de M y sus valores propios son `θ = 1/λ`. Los modos pedidos son los θ mayores.

Se construye una base M-ortonormal V a partir de un bloque inicial fijo y de aplicar `K⁻¹M` al último bloque. La ortogonalización se repite dos veces contra toda la base. La proyección `T = Vᵀ M K⁻¹ M V` da los pares `(θ, y)` y el residuo es `‖R y_último‖`, con R el acoplamiento al bloque siguiente. Se exige `1e-11 θ` en cada modo pedido.

Las filas sin masa no necesitan condensación. Si `m_s = 0`, la fila s de `Kφ = λMφ` dice `K_ss φ_s = −K_sm φ_m`, que es la misma recuperación estática de Guyan, y `K⁻¹M` la cumple siempre.

**Completitud.** Un bloque de b vectores solo garantiza b copias de un valor repetido. Por eso se cuentan los valores propios bajo un corte σ con la inercia de `K − σM`. El corte se pone entre el último modo pedido y el siguiente. Si el conteo no coincide, o la base se agota antes de converger, se repite con un bloque y una base mayores.

La inercia calculada es exacta para una matriz cercana. Un error relativo δ en las entradas balanceadas mueve λ en `δ φᵀ diag(K) φ` como mucho en orden de magnitud, con `δ ≈ n ε g`. Se acepta el factor solo si ese desplazamiento es menor que un décimo de la distancia de σ al modo más cercano.

## 4. Soluciones exactas de las pruebas

**Cadena de n resortes k, fija en un extremo.** Con carga P en la punta, cada resorte transmite P, luego `u_i = i P / k`. Con masas iguales m, `u_i = sin(iα)` cumple la recurrencia interior con `λ = (4k/m) sin²(α/2)`. El extremo libre exige `u_{n+1} = u_n`, es decir `cos((2n+1)α/2) = 0`, de donde `α = (2j−1)π/(2n+1)`.

**Masa solo en nudos alternos.** Dos resortes k en serie equivalen a uno de k/2, así que el espectro es el de la cadena con k/2.

**Malla de cinco puntos p × q con borde fijo.** `sin(aπi/(p+1)) sin(bπj/(q+1))` es vector propio con `λ = 4 − 2cos(aπ/(p+1)) − 2cos(bπ/(q+1))`.

**Seis cadenas iguales separadas.** Cada valor tiene multiplicidad seis, mayor que el bloque inicial de cuatro.

## 5. Ruta densa (MAM-1056)

La ruta densa era lenta por cómo recorría la memoria, no por sus operaciones. Cada pivote de LDLᵀ actualizaba las dos mitades de la matriz por columnas y volvía a comprobar la matriz entera. Jacobi buscaba el máximo en toda la matriz antes de cada rotación.

Ahora LDLᵀ actualiza solo el triángulo inferior por filas, y Jacobi recuerda el máximo de cada fila. Las expresiones, los pivotes y los empates son los mismos, y los resultados coinciden byte a byte con los anteriores.

## 6. Huella de `pdelta.rs` en val032

`crates/engine-api/tests/val032_runs.rs` compara el SHA-256 de `crates/engine-analysis/src/pdelta.rs` con `docs/validation-report/fixtures/val032/index.json`. Ese archivo cambió porque la reducción de P-Delta entrega ahora el triángulo disperso sin expandirlo. Se editó solo esa entrada del índice; no se regeneraron fixtures ni se tocaron tolerancias o referencias.

| Anterior | Nueva |
| --- | --- |
| `aef92054d4d8123143de78251672cedbfc9b4fe4f8402d1f0f1ed3e4b41503c2` | `16e12bbdf65bf5429479abb86b12c941d513ea6616705a2481ff781c9ddf3bfe` |

## 7. Modelos de hasta 10 000 nudos

**Techo anterior.** `SymMatrix::from_lower` rechazaba una matriz si su vista densa superaba 8 GiB, aunque nadie la leyera. Ahora la matriz dispersa no tiene ese límite y las rutas densas piden la vista con `try_dense`, que devuelve `ENG-E-0013` por encima de orden 8 192. A ese orden, cada copia ocupa 512 MiB y la ruta densa usa hasta cuatro. Si el factor disperso encontró un pivote nulo, el error es `ENG-E-0006` con su GDL.

**Paneles.** Un frente ancho se elimina en paneles de 64 columnas: `B₂₂ ← B₂₂ − L₂₁ D₁ L₂₁ᵀ` antes de pasar al panel siguiente. El resto se actualiza por franjas de 32 columnas, para que el trozo de L que se lee quepa en la caché L1. Las franjas no cambian el orden de las sumas de cada entrada. Los paneles sí lo cambian, y con él el redondeo, solo en bloques de más de 64 incógnitas.

**Varias cargas.** La sustitución resuelve cuatro columnas en cada pasada por L. Cada columna hace las mismas operaciones en el mismo orden que por separado.

**Pandeo.** `−Kg` se guarda dispersa y se intenta primero la misma ruta de modos que en modal. Si `−Kg` no es definida positiva en sus filas no nulas, se usa la ruta densa de antes.

**Contraste.** Una matriz de rigidez de pórtico 3D escrita aparte, resuelta con SciPy (biblioteca numérica general, no un programa de estructuras), da los mismos resultados en modelos propios de 1 000 a 6 400 nudos, con una torre de 60 pisos: desplazamientos y valores propios con diferencia relativa menor que 1e-11. El script no entra en el repositorio.

## 8. Grupos de modos casi iguales

En un edificio de plantas iguales, cada modo de una losa se repite casi igual en todas ellas. El espacio de `K⁻¹M` no separa un grupo así: con 20 pisos y 3 405 nudos, 20 modos tardaban 3 s y 24 no habían terminado a los 13 s, casi todo en el problema proyectado.

**Tramos.** Se guardan los modos ya convergidos. En σ, un poco por encima de la primera estimación que falta, se factoriza `K − σM` y se itera con `(K − σM)⁻¹M`. Sus valores `1/(λ−σ)` separan los modos próximos a σ aunque entre sí sean casi iguales. El espacio se mantiene M-ortogonal a los modos guardados, así que solo aparecen los que faltan, también si están repetidos.

**Cuándo termina.** La inercia de `K − σM` da cuántos modos hay por debajo de σ. Se sigue hasta tener todos esos, y tantos como se piden. Después se aplica el mismo recuento de siempre, con otra matriz, en un corte tras el último modo. Si algo no cuadra se vuelve al camino anterior.

**Factor indefinido.** `K − σM` se factoriza sin intercambios. Se acepta un crecimiento de hasta 1e4, porque la solución se refina y el recuento final no usa ese factor. Los crecimientos medidos fueron de 19 a 3 300. Con más, se prueba otro σ.

**Comprobación.** Plantas iguales de `p × q` unidas por muelles blandos `s`: `λ = μ_ab + s (2 − 2 cos(cπ/(N+1)))`, grupos de N modos exactos. Con N = 60 y cortes dentro del grupo, 1e-11 relativo. El edificio de 20 pisos da ahora 24 modos en 6 s, 40 en 14 s y 60 en 24 s.

Los modelos que ya convergían en el primer espacio no cambian.

## 9. Matrices grandes singulares o indefinidas

La ruta densa cuesta O(n³). Con 1 730 GDL tardaba 2 s en decir que un modelo es un mecanismo, y con 6 300, más de 2 minutos. Por encima de 8 192, una estructura inestable daba `ENG-E-0013` sin decir que pandea. Dividir las barras por dentro (`ENG-ELM-011`) lleva a esos tamaños modelos de pocos cientos de nudos.

Por encima de 2 048 GDL:

- **Pivote nulo.** Vale el diagnóstico disperso, que ya nombra el GDL y se usaba por encima de 8 192.
- **Crecimiento.** Se acepta `g ≤ 1e6` en vez de 100. Solo crece una matriz indefinida, como `K + Kg` pasado el pandeo. Los factores son los de una matriz que difiere en unas 1e-10 de la dada, y las soluciones se refinan.

Por debajo de 2 048 no cambia nada. Con más crecimiento, la ruta densa sigue hasta 8 192. Por encima, el error es `ENG-E-0006`: una matriz definida positiva no crece ni da un pivote nulo, así que la estructura es inestable o casi. No nombra un GDL, porque ninguno está suelto.

**Comprobación.** Malla de cinco puntos de 8 633 incógnitas menos `σ I`, con σ tras los valores propios 3, 700, 2 500 y 6 000: la inercia es exacta y la solución queda a menos de 1e-8. Pórtico de 324 nudos con barras de 2 y 4 partes: los autovalores negativos de `K + Kg` son tantos como los factores de pandeo menores que la carga, con 2, 6 y 8. La respuesta tarda 0,1 a 0,6 s.

## 10. Corte de control con modos iguales

Una planta simétrica tiene modos por parejas. Si el último modo pedido es el primero de una pareja, no hay hueco para el corte `σ`: a `1e-7` relativo del grupo, la inercia no es fiable y el factor se rechazaba. Los modos estaban bien, pero se pasaba a la ruta densa: minutos, o `ENG-E-0013` por encima de 8 192 GDL.

Ahora, si no hay hueco, se buscan 4, 12, 28… modos más y el corte va en el hueco relativo más ancho que siga a los pedidos. La inercia debe dar todos los que hay hasta ahí. Si hay hueco y aun así se rechaza el factor, se deja de ampliar en 28.

- **Vibración.** Sin su pareja falta masa efectiva. `ModeCount::Exactly` da `ENG-E-0007`; `ModeCount::WithEquals`, que usan modal, espectro y sismo en el tiempo, devuelve también los iguales al último, a `1e-7` relativo. El recuento por inercia es el mismo en los dos.
- **Pandeo.** Se devuelven los factores pedidos. Cada uno es correcto aunque otro lo repita. La ruta densa aplica la misma regla.

**Comprobación.** Seis cadenas iguales, con cortes dentro de un grupo de seis: 1e-11 relativo en las dos rutas. Pórtico de 324 nudos con 20 modos, donde el 21 es igual al 20: 1,1 s con una parte y 6 s con cuatro. Antes no había terminado a los 25 s, y con cuatro partes daba error. Con 60 modos y una parte, 2 s; en 1 183 nudos, 6 s.

## 11. Mismo resultado, menos trabajo

Cuatro cambios que no alteran ninguna suma ni su orden, así que los resultados son iguales bit a bit:

- **Sustitución por columnas.** Al resolver las filas bajo un panel, cada entrada resta sus términos en el mismo orden creciente, pero el bucle interior recorre memoria contigua y el compilador lo vectoriza.
- **Patrón.** Se une fila a fila a partir de los triángulos inferiores reducidos, ya ordenados. Antes se ordenaban todas las coordenadas y se buscaba la simétrica de cada una.
- **Vectores de carga.** Cada carga comprobaba el vector global entero, con coste cuadrático. Ahora comprueba solo lo que suma.
- **Barras.** Las cargas se agrupan por barra una vez, en lugar de recorrerlas todas por cada barra.

**Comprobación.** Pórticos de 108, 600, 2 352 y 5 832 GDL: el documento de resultados es idéntico byte a byte al anterior.
