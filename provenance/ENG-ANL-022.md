# Bitácora de sala limpia · ENG-ANL-022

- Ticket / PR: MAM-1055, envolventes de casos y combinaciones. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: `load_envelopes` en `engine-input/1` y en `results/1`; `RowEnvelope` y `combination::envelope` en `engine-analysis`.
- Fuentes permitidas usadas: ninguna. Es una búsqueda de máximos.
- Derivaciones propias: las de la sección 1.
- Código de terceros copiado: ninguno.
- Validación: `crates/engine-api/tests/load_envelopes.rs` y `crates/engine-analysis/tests/combination.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Qué se guarda

Una envolvente de fuerzas sueltas no sirve para diseñar: el mayor axil y el mayor momento pueden venir de combinaciones distintas. Por cada respuesta de una fila se guardan dos filas, la de su mayor y la de su menor, tal como estaban en la combinación que manda. En un empate exacto manda la primera de `of`.

Se lee de los resultados ya terminados, así que vale igual para `linearStatic`, P-Delta, espectro, historia y no lineales.

- **Barras y bandas.** Una combinación tiene, además de las secciones comunes, aquellas donde giran sus propios diagramas. `stations` compara solo las comunes; `extremes` recorre todas y da su x/L. Un corte dentro de una banda tiene dos secciones en el mismo sitio, antes y después de las cargas de sus nudos: se emparejan por orden.
- **Espectro.** Los extremos de una combinación sísmica no actúan juntos. Se conoce la terna de axil y momentos de `concurrent` (`[N, My, Mz]` en barras y bandas; `[Fz, Mx, My]` en pisos, o `[Fy, Mx, Mz]` en el plano). Lo demás queda en `null`, y no a cero ni con su propio extremo. El mayor se busca solo en `maximum` y el menor solo en `minimum`.
- **Derivas y presiones.** El caso ya trae el mayor y el menor entre sus líneas o nudos; aquí se añade qué combinación lo da.

`combination::envelope`, del núcleo, rechazaba láminas con `ENG-E-0013` y callaba pisos, bandas y suelo. Ahora los cubre, componente a componente.

## 2. Comprobaciones

| Qué | Contra qué | Diferencia |
| --- | --- | --- |
| Edificio con muro, pisos, grupos y banda, cuatro combinaciones con viento en los dos sentidos | Recorrido aparte de cada combinación en la prueba, con la fila entera y la causa | Ninguna |
| Losa sobre el terreno, tres combinaciones y un caso | Igual, con presiones y fuerza del suelo | Ninguna |
| Espectro con dos combinaciones | Igual, y `null` donde no hay terna | Ninguna |
| Viga biapoyada con carga hacia abajo y hacia arriba, en kN y m | `qL²/8`, `qL/2` y `qL³/(24EI)` | Menos de 10⁻⁹ |

## 3. Límites

- Una envolvente no está en equilibrio: hay que diseñar con sus filas.
- Con espectro no se sabe qué cortante acompaña al mayor momento.
- `modal`, `buckling.linear`, `randomVibration` y `footfall` no dan fuerzas que actúen juntas, y la rechazan.
