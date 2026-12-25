# Bitácora de sala limpia · ENG-ELM-014

- Ticket / PR: MAM-1055, elementos finitos sólidos para presas, macizos y suelo. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: crate nuevo `engine-elements-solid`, con el contrato propio `solid_law/1`. Sin conexión con el modelo de barras (sección 9); por los formatos de entrada, el método `solids` (sección 11).
- Fuentes permitidas usadas: las de la tabla.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica y con objetivos publicados, en `crates/engine-elements-solid/tests/`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

| Fuente | Qué se tomó |
| --- | --- |
| R. Pfefferkorn y P. Betsch, KIT, <https://publikationen.bibliothek.kit.edu/1000096665/149669630>, y la tesis de Pfefferkorn, <https://library.oapen.org/bitstream/id/d7e076ab-8e9d-4310-a1b1-53b0fc17ab9a/eas-elements-for-solid-mechanics-mesh-distortion-insensitive-and-hourglassing-free-formulations-with-increased-robustness.pdf>, leídos por extractos | Que los modos de Wilson son un caso de deformación mejorada, y la condición de la prueba de parcela. |
| Guía de ESRD de los ensayos NAFEMS, <https://www.esrd.com/wp-content/uploads/dlm_uploads/Benchmarks-Guide-Standard-NAFEMS-Benchmarks-Linear-Elastic-Tests.pdf>, y las páginas de Feel++ <http://docs.feelpp.org/toolboxes/latest/csm/NAFEMS-le1/index.html>, por extractos | Datos y objetivo de LE1. |
| Altair, <https://help.altair.com/2022/hwsolvers/os/topics/solvers/os/cantilevered_tapered_membrane_fv32_r.htm>, por extracto | Material y frecuencias objetivo de FV32. Las dimensiones (10 m, 5 m, 1 m) son conocimiento general. |
| Manual de Itasca, <http://docs.itascacg.com/pfc700/flac3d/zone/test3d/Fluid/FreeSurfaceSteadyStateFluidFlow/freesurfacesteadystatefluidflow.html>, por extracto | Que el caudal de Dupuit es exacto en la presa rectangular (Charny). |
| arXiv 2601.19357, <https://arxiv.org/html/2601.19357>, por extracto | Salida de la superficie libre a 0,6624 m en la presa de 0,5 × 1 m con 0,5 m aguas abajo. |
| Tutorial de DIANA de T4, <https://tutorials.dianafea.com/2DHeatTransferConvection.pdf>, y <https://badgermecx.com/software/benchmarks>, por extractos | Datos y objetivo de T4 (18,3 °C; 18,254 °C con malla fina) y objetivo de T3 (36,60 °C). Los datos de T3 son conocimiento general. |
| <http://docs.feelpp.org/toolboxes/latest/csm/NAFEMS-le10/index.html>, <https://www.seamplex.com/feenox/examples/mechanical.html> y la guía de ESRD ya citada, solo la documentación, por extractos | Geometría, apoyos, material y objetivo de LE10. |
| Clausen, Damkilde y Andersen, <https://vbn.aau.dk/ws/files/5145833/ClausenDamkilde.pdf>, y Sysala y otros, <https://dml.cz/bitstream/handle/10338.dmlcz/703006/PANM_18-2016-1_18.pdf>, por extractos | Retorno exacto en tensiones principales a cara, arista y vértice, y su tangente. |
| Sysala y otros, <https://arxiv.org/pdf/2101.01005>, por extractos amplios | Modificaciones A, B y C de Davis para la reducción de resistencia (ecuaciones 4.1 a 4.11) y por qué se usan. |
| <https://opengeorock.org/docs/fem2d/tutorials/02-slope-strength-reduction.html>, <https://opengeorock.org/docs/fem2d/theory/strength-reduction.html> y <https://xslope.org/en/latest/verification/ssrm>, solo la documentación, por extractos | Datos y factores publicados del talud 1 de Griffiths y Lane (1999): 1,4, y 1,380 de Bishop y Morgenstern. El artículo no se pudo abrir. |

Son conocimiento general, sin leer su fuente: las funciones de forma, Gauss, Lamé, Kirsch, la membrana de Cook y su referencia 23,96, la masa diagonal proporcional a la consistente y la recuperación por parches de Zienkiewicz y Zhu. También la presión extendida de Brezis, Kinderlehrer y Stampacchia, la parábola de Kozeny, Thiem, la madurez de Arrhenius y el esquema SDIRK2, las cargas de colapso de Prandtl y Reissner, y los conos de Drucker-Prager que pasan por Mohr-Coulomb. Las soluciones exactas se comprueban solas: las pruebas convergen a ellas.

## 1. Elementos planos

Una sola ley de seis componentes sirve para todos los dominios. En deformación plana `εzz = 0`; en revolución `zz` es la circunferencial `u/r`; en tensión plana se busca la `εzz` que anula `σzz`, y la tangente se condensa. Así una ley plástica escrita una vez vale también en tensión plana.

**Cuadrilátero de 4 nudos.** Se eligen modos incompatibles, `1 − ξ²` y `1 − η²` por dirección. B-bar quita el bloqueo por volumen pero no el de flexión. La integración reducida quita los dos, pero deja movimientos sin rigidez que habría que frenar con un factor. Los modos incompatibles quitan los dos sin ningún factor.

El gradiente de cada modo usa el jacobiano del centro por `det J₀/det J`, y su integral es nula en cualquier cuadrilátero plano. En revolución el radio pesa la integral y la burbuja tiene deformación circunferencial media; se resta esa media. Con integral nula una tensión uniforme no trabaja sobre los modos, que es la condición de la prueba de parcela. Los modos se eliminan dentro del elemento; con leyes no lineales se resuelve allí `∫Gᵀσ′ = 0`. Entra la tensión efectiva y no la total: así el agua en reposo no activa los modos.

**Cuadrilátero de 8 y triángulo de 6.** Isoparamétricos. El de 8 tiene dos integraciones, con nombre propio: 3×3, la mejor en elasticidad, y 2×2, para material casi incompresible o plástico.

**Cargas.** Peso y caras con Gauss. La presión de agua se integra solo bajo su nivel, cortando el lado donde lo cruza. En revolución las fuerzas son las del anillo completo.

**Tensiones en nudos.** Alrededor de cada esquina se ajusta por mínimos cuadrados un polinomio del grado del elemento a las tensiones de Gauss. No se mezclan materiales. En el borde se añaden los elementos vecinos hasta tener datos. La diferencia con las tensiones de Gauss, en energía, es el indicador de error.

## 2. Equilibrio de la malla

La matriz elástica se ensambla con `engine-assembly::assemble::assemble_matrix` y se factoriza una vez con `engine-linalg`. Cada paso de Newton usa GMRES con esa factorización como guía, porque la tangente plástica no asociada no es simétrica y `engine-linalg` solo factoriza matrices dispersas simétricas. Un problema elástico termina en una iteración.

Si un paso no converge se parte por la mitad. No llegar al final es un resultado, no un error.

## 3. Comprobaciones de los elementos planos

- Parcela de 3×3 cuadriláteros torcidos, en los tres dominios y con los cuatro elementos: tensión uniforme a 1e-13 relativo.
- Movimientos sin rigidez: 3 en el plano y 1 en revolución; uno más en el elemento de 8 nudos y 2×2 puntos aislado, que se documenta.
- Tubo de Lamé con ν = 0,3 y ν = 0,4999, en plano y en revolución. Orden medido del desplazamiento: 2,0 con 4 nudos y ≥ 3 con los cuadráticos. Error con 8 divisiones y ν = 0,4999: 0,3 % (4 nudos), 1,4e-5 (8 nudos y 2×2), 1,7e-4 (triángulo). El de 8 nudos y 3×3 da tensiones de Gauss inservibles con ν = 0,4999; su documentación lo avisa.
- Kirsch con 16×16: máximo de 2,94 (4 nudos), 3,01 (los demás), frente a 3.
- Viga de 10:1 con un elemento de canto en flexión pura: 1e-8, también con ν = 0,4999.
- Membrana de Cook con 8×8: 23,69, 23,88, 23,89 y 23,92, frente a 23,96.
- LE1 (92,7 MPa) con 12×18: 88,6, 93,2, 93,3 y 93,4 MPa.
- FV32 con 12×6 elementos de 8 nudos: 44,63, 130,06, 162,70, 246,15, 380,23 y 391,46 Hz, frente a 44,623, 130,03, 162,70, 246,05, 379,90 y 391,44.
- Fuerza y momento de cargas a mano, dilatación libre e impedida, material ortótropo girado 30°, y terreno con agua y tensión inicial en equilibrio.

## 4. Filtración y calor

Comparten `div(k·grad v) + fuente = capacidad·dv/dt` y las funciones de forma del sólido. La conductividad es un tensor simétrico cualquiera.

**Superficie libre.** Se probó primero bajar la conductividad donde la presión es negativa: el caudal salía a 0,4 %, pero la iteración tardaba cientos de vueltas o no acababa, y había que abrir y cerrar nudos de salida. Se cambió por la presión extendida: `v = −k(grad p/γw + H(p)·vertical)`, con `H` de 0 a 1. La matriz es constante y se factoriza una vez, el terreno seco queda con presión nula y, con presión nula en toda la cara de salida, el principio del máximo impide que entre agua por ella: no hay nudos que conmutar. Newton acaba en pocas iteraciones.

`H` sube entre cero y media altura del elemento. En reposo la presión decae sobre el nivel como `exp(−z/δ)`, y la cantidad de agua es correcta si la superficie se dibuja en `δ/e`; así se hace. A menos de un elemento de la cara de salida esa lectura queda baja.

El caudal de una presa rectangular sale exacto en cualquier malla: `x/L` está en el espacio de elementos y el término vertical no trabaja con él, así que el caudal discreto es la diferencia de `∫p dy` entre las dos caras.

**Calor en el tiempo.** SDIRK2 con γ = 1 − 1/√2: segundo orden, y amortigua lo que el paso no resuelve. El calor de hidratación entra como diferencia de una curva acumulada, con las mismas fórmulas que el calor almacenado; por eso no se pierde ni sobra calor con ningún paso. La edad puede seguir a la temperatura con Arrhenius; la curva y la energía de activación las da quien llama.

**Hacia el sólido.** `Flow::pore_pressure` y las temperaturas nodales son las entradas de `SolidLoads`. La succión no se pasa: daría una resistencia que la lluvia quita.

## 5. Comprobaciones de filtración y calor

- Presa rectangular de 9 × 6 m y de 0,5 × 1 m: caudal de Dupuit a 1e-14; lo que entra sale. Superficie a 0,03 m de la salida de la segunda: 0,697 m, y salida publicada a 0,6624 m.
- Dren de Kozeny con la superficie cortando los elementos: caudal a 0,5 % y superficie a 0,11 m con elementos de hasta 0,8 m; con la mitad de tamaño, 0,17 % y 0,055 m.
- Pozo de Thiem a 0,2 %, capas a 30° a mano, y columna con flujo ascendente: tensión efectiva media de cada elemento a 0,1 % de γ·1 m.
- Muro con fuente contra su serie de Fourier: 0,1 %, y orden 2 en el tiempo.
- T3: 36,60 °C a 0,02. T4: 18,25 °C a 0,1.
- Hidratación sin pérdidas: el calor de la curva a 1e-7 K con cualquier paso. Con madurez, contra la ecuación diferencial integrada aparte.
- Tubo con temperatura logarítmica, tensiones termoelásticas exactas: 0,2 %.

## 6. Plasticidad

Mohr-Coulomb y Drucker-Prager sin endurecimiento. La tensión de prueba se lleva a tensiones principales y vuelve a la superficie en forma cerrada. En Mohr-Coulomb, a la cara, a una de las dos aristas o al vértice; en el cono, a la superficie lateral o al vértice. La tangente es la derivada exacta de ese retorno, con el giro de los ejes principales incluido. Con dilatancia nula ningún flujo de la teoría trae una tensión desde más allá del vértice: se deja en él.

**Equilibrio.** El tamaño del residuo puede crecer camino de la solución y no sirve para decidir la longitud del paso. Se mira el trabajo del residuo sobre el paso, que baja y cambia de signo en el equilibrio. Si la búsqueda da vueltas, se añade a la tangente una parte de la elástica, y se quita cuando avanza. El mismo criterio resuelve los modos internos del elemento de 4 nudos. Antes se exigía que el residuo bajara: el talud de abajo se cortaba con un factor de 0,94 y desplazamientos todavía elásticos.

**Flujo no asociado.** Con mucha menos dilatancia que rozamiento, las ecuaciones de la plasticidad perfecta pueden no tener equilibrio, o tener varios, antes del colapso. Es de la teoría y no del elemento: aparece con los cuatro. `Advance::reached` lo dice. `Strength::associated` da la resistencia asociada de Davis, con la que el colapso está bien definido y queda algo del lado seguro.

**Reducción de resistencia.** Se aplica la carga completa desde cero con la resistencia dividida por factores crecientes, hasta cercar el que no tiene equilibrio. Si la dilatancia es menor que el rozamiento, cada intento usa la variante B de Davis. El factor que se devuelve es el mayor con equilibrio.

## 7. Comprobaciones de la plasticidad

- 600 deformaciones por ley y siete leyes, desde una historia no virgen: repetir la deformación no cambia la tensión, y la tangente coincide con la derivada numérica a 2e-4·E.
- Los puntos quedan sobre la pirámide a 1e-5 en caras, las dos aristas y el vértice, y el volumen plástico es sen ψ por el corte.
- El retorno asociado coincide a 1e-7 con el punto más cercano de la superficie, buscado aparte.
- Tangente de los cuatro elementos en los tres dominios contra la derivada de su fuerza: 1e-5.
- Zapata rugosa sobre terreno sin peso, media zapata de 1 m en 6 × 3 m, con 2, 4 y 8 elementos bajo ella y ν = 0,3. Para φ = 0, el error frente a 2 + π con la más fina es 5,1 % (4 nudos), 4,1 % (8 y 2×2), 3,5 % (triángulo) y 5,4 % (8 y 3×3), siempre por arriba. Para φ = ψ = 20° (Reissner, 14,83) pasa de 20,7 % a 9,2 % al partir los elementos, y extrapolado queda a menos de 3 %. El error es de primer orden porque el borde de la zapata es singular.
- Talud 1 de Griffiths y Lane, con φ = 20° y dilatancia nula: 1,361 con 16×10 elementos de 4 nudos, 1,337 con 32×20 y 1,349 con 16×10 de 8 nudos. Publicado: 1,380 y 1,4. Davis queda por debajo a propósito.

## 8. Elementos en tres dimensiones

**Hexaedro de 8 nudos.** El mismo tratamiento que el cuadrilátero: nueve burbujas `1 − ξ²`, `1 − η²` y `1 − ζ²` por dirección. En tres dimensiones el cambio de volumen tiene además términos `ξη`, `ηζ` y `ζξ` que ninguna burbuja compensa; se añaden tres modos de volumen puro. Los doce tienen integral nula en cualquier hexaedro. La altura de cada burbuja es el tamaño del elemento, `∛det J₀` (`√det J₀` en el plano): así los doce modos son deformaciones y el sistema que los elimina no mezcla escalas. Con altura 1, un hexaedro de 1 mm o de 1 km que plastificaba se rechazaba como si no tuviera rigidez.

**Tetraedro de 10 nudos.** Isoparamétrico con cuatro puntos. Casi incompresible queda rígido, y sus tensiones en los puntos no sirven; su documentación manda usar el hexaedro.

**Agua sobre una cara.** Se integra por tramos: en cada línea que cruza la cara, solo bajo el nivel, y entre líneas se parte donde el nivel cruza los bordes. El resultado es exacto en caras planas de cualquier forma.

Comprobaciones:

- Parcela de 3×3×3 bloques torcidos: tensión uniforme a 1e-11. Seis movimientos sin rigidez y ninguno más, y masa total exacta en los dos tipos.
- Viga de un hexaedro de canto flectada en los dos planos a la vez, con ν = 0,3 y 0,4999: desplazamiento exacto a 1e-7.
- Trozo de esfera gruesa (Lamé), 4 divisiones, con ν = 0,3 y 0,4999. El hexaedro da el desplazamiento con un error del 1,1 % y del 0,85 %, y el error de tensión se reduce a la mitad al partir los elementos. El tetraedro, 0,17 % y 5,1 %; en el primer caso el error de tensión baja 3,5 veces.
- Fuerza y momento del agua hasta media altura de una cara trapezoidal: a mano, 1e-12.
- LE10 (−5,38 MPa), en el nudo con tensiones suavizadas. Hexaedros: −5,63 con 12×8×4 y −5,47 con 24×18×12. Tetraedros: −5,55 con 8×6×6 bloques y −5,47 con 12×9×8; extrapolado con segundo orden, −5,40.
- Triaxial de Mohr-Coulomb con ψ = 10°: rompe a `k·σ3 + 2c√k` a 1e-7.
- Presa rectangular en tres dimensiones: caudal de Dupuit a 1e-8.

## 9. Qué falta en los contratos del motor

El crate no entra en `element/1`. No se han cambiado los contratos ni se han forzado los elementos. Lo que hace falta, en orden:

1. **Resultados en puntos.** `Element::recover` pide acciones de extremo y estaciones `x/L`, que aquí no existen. Un trait `ContinuumElement: Element`, hermano de `SurfaceElement`, con `recover_solid(ctx, u_e, committed) -> Vec<SolidPoint>` (posición, volumen, deformación y tensión de seis componentes, deformación plástica). `Element::recover` devolvería `ENG-E-0013`, como en las superficies. La recuperación suavizada necesita además la malla entera: es una función del modelo, no del elemento.
2. **Cargas.** `MemberLoad` no tiene fuerza por volumen, ni cara, ni valores por nudo. Tres variantes nuevas: `Body { force_per_volume }`, `Face { face, pressure o traction, una por nudo de la cara }` y `Field { temperature, pore_pressure, initial_stress, uno por nudo }`. La última no es solo una carga: cambia la tensión, así que pasa por `respond_loaded`, que ya recibe las cargas. `MemberLoad::Pressure` vale para agua sobre una cara si se le añade el índice de la cara, pero mide el nivel en Z también en el plano.
3. **Tangente no simétrica.** `ElementResponse::tangent` es simétrica en la versión 1, y `assemble_matrix` lo exige exacta. Con flujo asociado basta: la tangente es simétrica salvo redondeo y se ensamblaría con `assemble_matrix_with_tolerance`, que ya existe. Con flujo no asociado hacen falta un campo `symmetric: bool` en la respuesta, un ensamblaje general y una factorización LU dispersa en `engine-linalg`, o el GMRES de este crate.
4. **Grado de libertad escalar.** `Dof` solo tiene traslaciones y giros. La filtración y el calor no caben en `Model`. No se propone añadirlo: son otro problema sobre la misma malla, y mezclarlo obligaría a cada método a distinguir unidades.
5. **Nudos sin giro.** `dofs_per_node` ya admite `[Ux, Uy]` y `[Ux, Uy, Uz]`, y la numeración también. Unir una viga a un sólido pide además una condición que transmita el momento, porque el sólido no tiene giros.

## 10. Límites

- Pequeños desplazamientos y material sin endurecimiento ni tracción limitada: el terreno resiste tracción hasta `c/tan φ`.
- Flujo muy poco dilatante con carga cercana al colapso: ver la sección 6. Se ofrece la resistencia de Davis.
- Una tensión inicial dada no se equilibra ni limita por la resistencia.
- La masa diagonal y los modos de vibración son los del cuerpo elástico.
- El agua y el sólido van en un sentido: la filtración carga el sólido, y este no cambia la filtración. No hay consolidación.
- El `Quad8` de 3×3 puntos no sirve para material casi incompresible o plástico; su documentación lo dice.
- La carga de colapso converge por arriba y con primer orden en presencia de esquinas: hay que comparar dos mallas.
- LE11 no se comprobó: no se encontró su geometría escrita en una fuente abierta.

## 11. Conexión con la API: método `solids`

**Un método con tres bloques.** `mesh` es común, y `seepage`, `heat` y `stress` son opcionales, con al menos uno. Quien solo quiere filtración escribe la malla y `seepage`. Con métodos separados, la filtración y las tensiones irían en dos peticiones, y la presión de poros habría que copiarla de una a otra. Aquí la etapa nombra el flujo o el cálculo de calor, y los tres trabajan en los mismos nudos.

**El agua empuja también por fuera.** La presión de poros sola deja el cuerpo en equilibrio con una presión igual en el contorno, así que falta la del agua libre. La etapa que toma un flujo la pone en los lados de sus `heads`, hasta su nivel, salvo con `pushes = false`.

**Mallas.** `Mesh::from_blocks` (`blocks.rs`) divide cuadriláteros y hexaedros de lados rectos, con interpolación lineal de sus esquinas. Dos nudos a menos de una millonésima del lado menor de un elemento son el mismo. Después comprueba dos cosas: ninguna cara es de más de dos elementos, porque los bloques se solaparían, y ningún nudo del contorno está sobre una cara que no lo tiene, porque habría una grieta que nadie pidió. Un solape sin caras comunes no se detecta.

**Etapas.** Una etapa incompleta no sigue: las que parten de ella llevan `reason`. Seguir desde un equilibrio parcial daría un camino de cargas que nadie pidió. `advance_with_check` y `strength_reduction_with_check` permiten cancelar antes de cada iteración.

**Tensiones.** Se dan suavizadas por material y nudo, con el error estimado del cuerpo y la celda que más aporta. Las de los puntos de integración, solo con `points`.

**Comprobaciones por la interfaz pública** (`crates/engine-api/tests/solids.rs`, `crates/engine-elements-solid/tests/blocks.rs`):

- Tubo grueso de Lamé con los extremos sujetos, 16 elementos de 8 nudos: desplazamiento a 1e-5, tensión en los puntos a 2e-3 y fuerza en los extremos a 1e-6. Las mismas cifras en SI y en kN-m.
- Presa rectangular con superficie libre: caudal de Dupuit a 1 %. En la etapa que toma ese flujo, la reacción horizontal es el empuje del agua de las dos caras, `γ(h1² − h2²)/2`, a 1e-9, y la vertical, el peso. Con `pushes = false`, la reacción horizontal es nula: es la prueba de que el empuje viene de fuera. Caudal y presión también en N-mm.
- Terreno bajo agua quieta: la tensión efectiva en la base es la del peso sumergido, a 1e-9.
- Muro que se enfría: su serie a 3e-3. Una temperatura lineal en un cuerpo libre no deja tensión.
- Bloque de arcilla entre lados libres: se para en `2c`, con aviso, y el factor de seguridad es el exacto a 2e-3.
- Columna de dos materiales con nudos y celdas dados, en el espacio: a mano, 1e-9.

**Fallo del núcleo que encontró esta conexión.** Un bloque comprimido entre lados libres por encima de su resistencia se daba por equilibrado, con desplazamientos de 1e13 m y `reached = 1`; en una reducción de resistencia, ese intento contaría como estable, del lado inseguro. Todo el bloque fluye a la vez, así que nada frena el movimiento. La escala del redondeo se tomaba de la deformación total, y con esa deformación cualquier residuo parecía redondeo. Ahora se descuenta la deformación plástica, que no da tensión. Los casos anteriores no lo mostraban porque en ellos siempre queda terreno elástico alrededor. La prueba del bloque de arcilla lo vigila.

**Paso de tiempo del calor.** La documentación pedía pasos no mucho menores que `c h²/(6k)`. El esquema usa en cada etapa una parte `γ = 0,293` del paso, así que el límite sin ondas es `c h²/(6γk) ≈ 0,6 c h²/k`. Con un paso de 1,2 veces el valor antiguo la temperatura se pasaba un 5 %. Corregido.

**Tamaño.** Tiempo de un núcleo y memoria en release, con la máquina compartida: 100×100 elementos de 4 nudos, 1,0 s y 0,13 GB; 200×200, 8 s y 0,52 GB; hexaedros 16³, 5 s y 0,33 GB, y 24³, 46 s y 1,2 GB; superficie libre y dos etapas en 100×100, 7 s; hidratación con madurez en 100×100 y 240 pasos, 29 s; factor de seguridad de un talud con 2048 elementos, 74 s. De ahí salen los límites de 50 000 nudos en el plano y 16 000 en el espacio.
