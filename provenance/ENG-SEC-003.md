# Bitácora de sala limpia · ENG-SEC-003

- Ticket / PR: MAM-1055, hormigón `concrete.parabolic` y sección de fibras. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-23 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: ley `uniaxial/1` de kind `concrete.parabolic` y sección `section/1` de kind `fiber_section`.
- Fuentes permitidas usadas: `docs/AXES_CONVENTION.md` y el código y las bitácoras de este repositorio. No se abrió ningún libro, artículo ni página externa.
- Derivaciones propias: las de este documento. La forma de la curva es una elección: parábola, recta y meseta.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-laws/tests/fibers.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Hormigón

Parámetros positivos: `fc`, `ec0`, `fcu`, `ecu`, con `0 ≤ fcu ≤ fc` y `ecu > ec0`. Los da el usuario; el motor no propone valores. Con tracción positiva y `x = −ε/ec0`:

- Hasta `ec0`: `σ = −fc x (2 − x)`. Es la parábola que pasa por el origen y tiene su vértice en `(ec0, fc)`; su pendiente inicial es `E₀ = 2 fc/ec0`.
- De `ec0` a `ecu`: recta de `fc` a `fcu`.
- Después: `−fcu` constante.

La historia es `ε_min`, la mayor compresión alcanzada. Al descargar se sigue una recta de pendiente `E₀` hasta tensión nula, y desde ahí la grieta se abre y se cierra sin tensión. La recarga vuelve por la misma recta. No hay resistencia a tracción, ni daño de la rigidez de descarga, ni aumento de resistencia por confinamiento: el confinamiento se representa con los cuatro parámetros.

`over_length` estira la rama entre `ec0` y `ecu` para la barra de fibras; la derivación está en `ENG-ELM-010`, apartado 4.

## 2. Sección

`ε(y) = ε0 − κz y`, `N = Σ σ A`, `Mz = −Σ y σ A`. La tangente es `[Σ Et A, −Σ y Et A; −Σ y Et A, Σ y² Et A]`. La historia es la de las fibras, en su orden. `y` se mide desde el eje de la barra, esté donde esté el centroide.

Con n franjas iguales, la inercia elástica de un rectángulo es la exacta por `1 − 1/n²`: con 20 franjas falta un 0,25 %.

Las barras de armadura se suman a los rectángulos sin descontar el hormigón que ocupan.

## 3. Comprobaciones

- Envolvente, descarga, recarga y grieta en puntos calculados a mano; parámetros fuera de rango.
- Rectángulo con deformación nula abajo y `ec0` arriba: la integral cerrada de la parábola da `N` y `Mz`, con el signo del lado comprimido.
