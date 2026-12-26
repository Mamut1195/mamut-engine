# Bitácora de sala limpia · ENG-SEC-014

- Ticket / PR: MAM-1055, columnas y muros mixtos, y resistencia de una viga mixta con unión parcial. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: `Section::with_profile` y `Section::with_connection` de `engine-design` (`section/joined.rs`), y `profiles` en las secciones de `concreteSections` y `concrete_design`.
- Fuentes permitidas usadas: ninguna leída para este ticket. El método de las deformaciones límite y el de dos fibras neutras para la unión parcial son conocimiento general sin verificar en una fuente concreta.
- Derivaciones propias: todas las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica y con sumas de fibras propias, en `crates/engine-design/tests/composite.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Perfil

Es una forma cualquiera, con huecos, que trabaja igual a tracción y a compresión. Dentro del contorno ocupa el sitio del hormigón, que se resta con la curva de su zona; fuera, se suma sin más. Sirve para un perfil embebido, un tubo relleno (el contorno es el relleno), un muro con perfiles en los bordes y una viga bajo una losa. La superficie `N-My-Mz` sale de la búsqueda de siempre, con el plano límite de [ENG-SEC-012](ENG-SEC-012.md).

El acero no tiene límite de deformación, salvo `steel_limit`. Quien llama da la curva del hormigón confinado por el tubo.

## 2. Unión parcial

Los conectores dúctiles pasan entre las dos partes una fuerza `Q` como mucho. En la resistencia, la parte conserva la curvatura y se le suma una deformación uniforme `δ`, el deslizamiento, hasta que su axil es `±Q`. El axil crece con `δ`, así que hay una sola solución y se halla por intervalos. Con flexión sola equivale a la teoría plástica de dos fibras neutras. `Q` es la suma de los conectores entre la sección y el punto de momento nulo más cercano, y la da quien llama, o la calcula [ENG-SEC-013](ENG-SEC-013.md).

## 3. Comprobaciones

Errores medidos el 2026-12-25.

| Caso | Referencia | Error |
| --- | --- | --- |
| Viga de alas desiguales bajo losa, unión total | Momento plástico a mano | 6e-7 |
| La misma con el 30, 60 y 95 % de la unión | Dos fibras neutras a mano | 1,2e-5 |
| La misma con momento negativo | Momento plástico del perfil solo | 6e-7 |
| Placa excéntrica embebida y tubo circular relleno, tres esfuerzos esviados cada uno | Suma de 700 × 700 fibras | < 1e-3 de la compresión pura (tolerancia; la malla de fibras manda) |
| Compresión y tracción puras de los dos | Áreas por tensiones | 1,5e-16 |

Las diferencias de las tres primeras filas vienen de la parte elástica junto a la fibra neutra, que la teoría plástica no tiene.

## 4. Límites

- El perfil abolla solo por las paredes que se nombran en `local_buckling`: [ENG-SEC-015](ENG-SEC-015.md).
- La esbeltez de la columna entra por `slenderness` de `concrete_design`, como en el hormigón armado.
- El deslizamiento cuenta en la resistencia. En servicio la unión se toma rígida; las flechas con conectores deformables están en [ENG-SEC-013](ENG-SEC-013.md).
- Un perfil no puede cruzar el contorno ni una región.
