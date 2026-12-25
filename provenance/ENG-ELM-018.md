# Bitácora de sala limpia · ENG-ELM-018

- Ticket / PR: MAM-1055, muros y losas no lineales. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: `ReinforcedShell` en `engine-elements-shell`; `reinforced` de `model.shell_sections` en `engine-input/1` y `strains` de cada lámina en `results/1`.
- Fuentes permitidas usadas: el código y las bitácoras de este repositorio. No se abrió ningún libro, artículo ni página externa. La fórmula del panel sale del equilibrio, abajo.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-elements-shell/tests/reinforced.rs` y `crates/engine-api/tests/reinforced_shells.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Elemento

Los desplazamientos son los de la lámina elástica de cuatro nudos (ENG-ELM-008), con sus dos modos incompatibles por componente. En cada punto de Gauss el espesor se divide en franjas con dos puntos cada una, a `±h/(2√3)`, de modo que la flexión en reposo es exacta. Cada punto lleva `CrackedConcrete` (ENG-MAT-005) y cada capa de barras una ley de un eje según `[c², s², sc]`.

Las amplitudes de los modos se hallan dentro del elemento: su fuerza debe ser cero. Newton con la tangente, o con la rigidez en reposo si la tangente no es definida positiva, y la corrección se acorta donde el trabajo de la fuerza desequilibrada cambia de signo. Las amplitudes aceptadas son parte de la historia, para que la deformación de cada punto se pueda recuperar. La tangente se condensa; donde el hormigón se ablanda, los modos conservan una parte de su rigidez en reposo solo en la tangente, no en la fuerza.

El cortante transversal y la unión del giro normal son elásticos.

## 2. Panel a cortante

Con las dos armaduras en fluencia, `ax·fy` y `ay·fy` por ancho, y el hormigón con tensión solo según `θ`: `ax·fy = t·cot θ`, `ay·fy = t·tan θ`; `t = fy·√(ax·ay)`.

## 3. Comprobaciones

- Cuadrilátero alabeado y sin ángulos rectos: igual a la lámina elástica en reposo, a 1e-6; tangente contra diferencias finitas con fisuras, fluencia e historia previa, a 2e-5 de la mayor rigidez; un movimiento de sólido no da fuerza.
- **Panel** con `ax/ay = 2,4`, en los dos sentidos: `fy·√(ax·ay)`, a menos del 1 %, del que 0,5 % es el endurecimiento del acero.
- **Franja de losa** con armadura distinta en cada cara, en los dos sentidos, hasta 25 veces la curvatura de fluencia: momento contra una integración propia de 4000 franjas, a 5e-3.
- **Muro** de 1,5 × 6 m, 900 kN y armadura asimétrica, contra una barra de fibras: resistencia 7,6 % mayor con 8 × 3 elementos, 5,2 % con 12 × 3 y 0,9 % con 24 × 6. Converge.

## 4. Límites

- Solo cuatro nudos, desplazamientos pequeños y sin temperatura.
- Cuando muchas fisuras se abren o se cierran a la vez no hay equilibrio cerca y el paso se divide muchas veces: en un muro de 2 × 3 elementos llevado a 15 mm, dos pasos de 38 pidieron 447 y 935 iteraciones, y los demás de 2 a 8.
- No ve el punzonamiento ni el cortante de una losa.
- Con barras del todo plásticas (`b = 0`) en dos direcciones, el panel es un mecanismo de más de un grado de libertad y la curva se detiene con aviso.
