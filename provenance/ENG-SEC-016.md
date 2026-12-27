# Bitácora de sala limpia · ENG-SEC-016

- Ticket / PR: MAM-1055, cuantía equilibrada. Sin PR.
- Autor: Amp, subagente · 2026-12-27.
- Rol: implementador.
- Contrato implementado: `SectionStrength::balanced` (`section/balanced.rs`) de `engine-design` y `strength.balanced` en las secciones de `concreteSections` y `concrete_design`.
- Fuentes permitidas usadas: ninguna leída para este ticket. La cuantía equilibrada de una sección rectangular es conocimiento general.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. El estado

Con la cara comprimida en una dirección, el plano queda fijado por dos deformaciones: `−εcu` en el hormigón más comprimido y `εy` en el acero más profundo. Entonces la fibra neutra está a `x = d·εcu/(εcu + εy)`, sin que importen la forma, las leyes ni el axil. En un tendón cuenta lo que le falta para fluir, `εy − ε₀`. La fluencia es el final del primer tramo recto de su curva, o el dato `yield_strain`.

## 2. La cuantía

En una sección con varias capas no hay una sola área que buscar. Se toma como un grupo toda barra adherida que el plano estira, en sus sitios y con sus proporciones, y se busca por cuánto multiplicarla. Con `T` la fuerza de ese grupo, `N` el axil pedido sin factor y `R` la fuerza de lo demás (hormigón y barras comprimidas, menos el hormigón que ocupan):

`λ = (N − R)/T`, `As,b = λ·As`, `ρb = As,b/Ac(d)`

`d` es la profundidad del centroide del grupo y `Ac(d)`, el área de hormigón hasta ella: `b·d` en un rectángulo. No depende de cuánta armadura tenga la sección, solo de su reparto. Si `λ ≤ 0`, el hormigón ya no equilibra tanta compresión y no hay cuantía.

`concrete_ratio` usa solo el hormigón: `λ = C/T`. Con una capa es la fórmula habitual. Se dan las dos porque unas normas limitan la armadura total y otras la diferencia con la comprimida; elegir es de la norma.

Los perfiles no son barras que se puedan quitar en proporción. Con ellos sale el estado y no la cuantía.

## 3. Comprobaciones

| Caso | Referencia | Tolerancia |
| --- | --- | --- |
| Rectángulo, una capa, bloque, dos armaduras y factor de reducción | `0,85·f·β/fy · εc/(εc + εy)` | 1e-10 |
| Dos capas traccionadas y una comprimida, parábola, axil 0, −300 y 200 kN | Fuerzas a mano, con media `1 − 2/10,5` | 1e-6 |
| Círculo, L con hueco y L con tendones, cinco ángulos y axiles, curvas de puntos | La sección con `As,b` en los mismos sitios da el axil pedido | 1 N |
| Perfil | Fibra neutra a mano | 1e-9 |

## 4. Límites

- Una barra sin adherencia da una fuerza constante, y entra en `R`.
- Si el hormigón o el límite del acero agotan la sección antes de la fluencia, no hay estado, y el error lo dice.
