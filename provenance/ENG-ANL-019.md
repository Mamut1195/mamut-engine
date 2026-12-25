# Bitácora de sala limpia · ENG-ANL-019

- Ticket / PR: MAM-1055, construcción por etapas y acortamiento de columnas. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: módulo `stages` de `engine-analysis` y método `stagedConstruction`. La fluencia está en [ENG-ANL-020](ENG-ANL-020.md) y los tendones en [ENG-ANL-021](ENG-ANL-021.md).
- Fuentes permitidas usadas: ninguna leída para este ticket. Lo que es conocimiento general va marcado así.
- Derivaciones propias: todas las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-analysis/tests/stages.rs` y `crates/engine-api/tests/staged.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Problema

Una estructura que se construye por partes no tiene los esfuerzos de la que aparece de golpe. En cada etapa entran y salen barras, muelles, láminas y apoyos, actúan cargas, se mueven apoyos y se tesan tendones. Cada pieza nace sin tensión sobre la posición que tienen entonces sus nudos.

## 2. Estado de una pieza

Cada pieza guarda el desplazamiento elástico `w` cuyas tensiones, con el módulo del modelo, son las reales, y sus cargas acumuladas. Con la rigidez `K₀` del elemento, sus fuerzas en los nudos son `K₀ w − P`, y sus secciones salen de `Element::recover(w, cargas)`. Así sirve para cualquier elemento lineal sin tocarlo.

En un cambio súbito `Δw = r Δu`, con `r` el módulo de ese día entre el del modelo. Una pieza nueva empieza con `w = 0`, sea cual sea la posición de sus nudos: nace sin tensión.

## 3. Equilibrio

En cada paso se escribe con las fuerzas totales, no con sus cambios:

```text
Σ r K₀ Δu = F_total + Σ P − Σ K₀ w
```

- Quitar una pieza la saca de las dos sumas: su fuerza queda sin equilibrar y pasa al resto.
- Quitar un apoyo deja libre su grado de libertad, con el mismo efecto que aplicar su reacción al revés.
- Los errores de un paso se corrigen en el siguiente. Se rechaza un desequilibrio mayor que 1e-7 de las fuerzas internas.

Los grados de libertad que ninguna pieza alcanza quedan quietos. Un diafragma une solo los nudos que ya existen. Una carga sobre lo que no existe no actúa, y si un caso no carga nada en su etapa es un error.

## 4. Posición de los nudos nuevos

`design`: empiezan en su sitio de los planos, que es nivelar cada piso al construirlo. `deformed`: siguen a la estructura deformada. Para esto último se da a las piezas nuevas, sin cargas, la forma de menor energía que une los nudos que ya estaban; si solo se unen por un extremo, es un movimiento rígido exacto. La posición cambia los desplazamientos y no los esfuerzos, porque el análisis es lineal.

## 5. Acortamiento de columnas

Con `z` hacia arriba y cada nudo en su nivel de diseño al construirlo: `after` es lo que baja desde entonces; para que acabe en su nivel hay que construirlo `raised = after` más alto. La columna de debajo se apoya en un nudo que se construyó `raised₋₁` más alto y ya ha bajado `before`, así que mide `longer = raised − raised₋₁ + before` más.

## 6. Combinaciones

El estado de una etapa se separa en dos que suman: el efecto de los tendones desde que se tesaron, que se sigue aparte con las mismas matrices, y lo demás. Una combinación da un factor a cada uno y añade cargas que actúan sobre la estructura de esa etapa y se van.

## 7. Comprobaciones

Errores relativos medidos el 2026-12-25 con las pruebas de depuración, salvo donde se da la unidad.

| Caso | Referencia | Error |
| --- | --- | --- |
| Pórtico asimétrico con asiento, temperatura, carga puntual y barra dividida, en una etapa | `StaticLinear` | 7e-14 |
| Edificio con láminas, diafragmas, cercha y temperaturas, en una etapa | `linearStatic` | 6e-14 m; 2e-5 N en fuerzas de hasta 180 kN |
| Columna de tres tramos desiguales con peso propio | Suma a mano; con las longitudes corregidas acaba a 12 m | 2e-16 |
| Viga de 6 y 9 m construida por vanos | Ecuación de tres momentos | 0 en binary64 |
| Tramo nuevo en la punta de un voladizo deformado | Flecha y giro a mano | 6e-16 |
| Retirar un puntal, como barra y como apoyo | La estructura sin él | 3e-14 |

## 8. Límites

- Pequeños desplazamientos: no hay segundo orden entre etapas.
- Elementos lineales. Las barras de fibras, los muelles no lineales y los lechos que solo comprimen se rechazan. Sumarles las etapas exige un Newton con piezas que nacen a mitad de la historia.
- Una pieza retirada no vuelve con el mismo identificador.
