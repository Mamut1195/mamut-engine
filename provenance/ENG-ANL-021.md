# Bitácora de sala limpia · ENG-ANL-021

- Ticket / PR: MAM-1055, tendones pretensados y postesados. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: módulo `tendon` de `engine-loads`, `stages/hosts.rs` de `engine-analysis` y `tendons` de `stagedConstruction`.
- Fuentes permitidas usadas: ninguna leída para este ticket. Lo que es conocimiento general va marcado así.
- Derivaciones propias: todas las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-analysis/tests/stages.rs` y `crates/engine-api/tests/staged.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Trazado

Sobre una línea recta, con desviaciones `[y, z]`. Cada tramo es recto, una parábola por su punto medio o dos parábolas sin pendiente en los extremos. Se corta en cuerdas y también donde cambia la barra o la lámina. El ángulo girado sale de las tangentes exactas, no de las cuerdas, y un quiebro entre tramos cuenta.

## 2. Fuerza al tesar

`P = P₀ exp(−μα − ks)`, conocimiento general. Al tirar de un extremo la fuerza solo sube donde el tendón se mueve hacia el gato: `P = max(P, P_gato e^{−a})`. Al ceder el anclaje se mueve al revés: `P = min(P, C e^{a})`, con `a` el exponente desde ese anclaje. `C` se busca para que la deformación perdida sea la penetración de cuña. Aplicadas en orden, las dos reglas cubren uno o dos gatos, y una penetración que llega al otro extremo.

## 3. Fuerzas sobre la estructura

Cada cuerda tira de su pieza con dos fuerzas opuestas en sus extremos. Como carga puntual con su momento dan los nudos por `Element::load_vector`; en una lámina, con las funciones bilineales de sus esquinas. Por reciprocidad, ese mismo vector cambiado de signo da cuánto se alarga la cuerda con los movimientos de los nudos.

La fuerza sigue a la estructura: `ΔP = E_p A_p ε − relajación`, por cuerda si hay adherencia y con la media de toda la longitud si no. Por eso el acortamiento elástico de las etapas siguientes, la fluencia y la retracción quitan fuerza sin fórmulas aparte. En la etapa en que se tesa con gatos la fuerza se impone; un pretesado, en cambio, pierde también en su transferencia. Se resuelve por iteración, sin meter el tendón en la matriz.

## 4. Relajación

La pérdida a deformación constante la da quien llama. En cada paso se busca la tensión inicial que, solo por relajación, habría bajado a la actual, y se le aplica la pérdida de ese intervalo. Es exacto a deformación constante y da menos pérdida cuando el hormigón también se acorta.

## 5. Momentos secundarios

La parte primaria de cada sección es la que el tendón equilibra dentro de la pieza: lo que dan sus cargas con los extremos quietos menos lo que esos extremos transportan. `primary: false` la quita, y del pretensado quedan los esfuerzos hiperestáticos.

## 6. Comprobaciones

Errores relativos medidos el 2026-12-25 con las pruebas de depuración, salvo donde se da la unidad.

| Caso | Referencia | Error |
| --- | --- | --- |
| Rozamiento por longitud y penetración | Solución cerrada | 8e-7 |
| Penetración que llega al otro extremo | Relación `e^{kL}` y deformación total | 2e-16 |
| Dos vanos de 6 y 9 m, tendón con excentricidad en el apoyo | Método de las fuerzas | 7e-4, 64 cuerdas |
| Parábola con `q = 8Pe/L²` | Sin flexión | por debajo de 1e-3 de `Pe`, tolerancia de la prueba |
| Transferencia, tracción posterior, fluencia y retracción; adherente y no adherente | Equilibrio de la sección a mano | 7e-10 |
| Relajación en una viga elástica | `ρP/(1 + E_pA_p f)` | 7e-10 |
| Losa de 8 × 3 m con tres tendones que no siguen la malla | `N = −P/b` y carga equilibrada | 4e-6 en el axil; el momento que queda, por debajo del 2,3 % del de la carga (tolerancia) |

## 7. Límites

- La deformación de una barra entre sus nudos no cambia la fuerza del tendón: `member_parts` la divide por dentro.
- El eje de referencia es recto. Una desviación horizontal da trazados curvos en planta, pero no arcos cerrados como los de un depósito.
- Un tendón sin adherencia reparte su cambio de fuerza sin rozamiento.
- No se retira un tendón tesado ni la pieza que lo contiene.
