# Bitácora de sala limpia · ENG-ELM-014

- Ticket / PR: MAM-1055, elementos finitos sólidos para presas, macizos y suelo. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: crate nuevo `engine-elements-solid`, con el contrato propio `solid_law/1`. Sin conexión con el modelo de barras ni con los formatos de entrada (sección 9).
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

Son conocimiento general, sin leer su fuente: las funciones de forma, Gauss, Lamé, Kirsch, la membrana de Cook y su referencia 23,96, la masa diagonal proporcional a la consistente y la recuperación por parches de Zienkiewicz y Zhu. Lamé y Kirsch se comprueban solos: la prueba converge a ellos.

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
