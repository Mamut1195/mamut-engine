# Bitácora de sala limpia · ENG-GEO-023

- Ticket / PR: MAM-1055, suelo claveteado y capas de refuerzo en `slopes`. Sin PR.
- Autor: Amp, subagente · 2026-12-27.
- Rol: implementador.
- Contrato implementado: en `engine_geo::slope`, `Anchor::head_strength`, `Limit`, `Pull` y `Body::pulls`; en `engine-input/1`, `anchors[].head_strength` y `anchor_forces`; en `results/1`, `solutions[].anchors`. También en TOML, Rust y Python.
- Fuentes permitidas usadas: las de la sección 2.
- Derivaciones propias: las de la sección 1.
- Código de terceros copiado: ninguno. No se añade ninguna crate.
- Validación: a mano, en `crates/engine-geo/tests/slope.rs` y `crates/engine-api/tests/geotechnics.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Fuerza de un clavo

Un clavo es un anclaje de [ENG-GEO-018](ENG-GEO-018.md) con el bulbo en toda su longitud. Donde lo corta la superficie de rotura, a `a` de la cabeza y `b` de la punta, da la menor de tres fuerzas por metro de talud:

```text
barra     T
arranque  q·b
cabeza    Tc + q·a
```

Es la envolvente de tres zonas: sube desde la cabeza, se queda en la barra y baja hasta la punta. Si el bulbo es más corto que el anclaje, `q` solo cuenta dentro de él. Sin `head_strength`, la cabeza lo sujeta todo y el resultado es el de antes.

La fuerza entra en los cinco métodos y en las búsquedas como hasta ahora: `passive`, dividida por F, o `active`, entera. Una capa de geomalla es un anclaje horizontal con el arranque a cada lado de la superficie, y así se comprueba la estabilidad mixta de un muro de [ENG-GEO-022](ENG-GEO-022.md).

Una superficie puede salir a cualquier altura de un paramento vertical. Antes se rechazaba como si acabara dentro del terreno.

## 2. Fuentes

- FHWA GEC 7 (2015), en extractos: https://www.fhwa.dot.gov/engineering/geotech/pubs/nhi14007.pdf. Arranque `π·qu·D·Lp`, con un ejemplo de 51,2 kip.
- Envolvente de tres zonas, en extractos: https://highways.dot.gov/media/110781 y la guía de Snail, de Caltrans. Solo la guía, no el programa.
- Clouterre (1991), citado en un informe del NCHRP: la fuerza en la cabeza es de 0,6 a 1 veces la mayor del clavo, según la separación. No se programa: `head_strength` es lo que la cabeza resiste, y lo da quien llama.

No leídos: el original de Clouterre ni la ecuación 5.1 de GEC 7.

## 3. Comprobaciones

| Prueba | Referencia | Tolerancia |
| --- | --- | --- |
| Clavo por un plano, con cada uno de los tres límites, y su factor | cuña a mano | 1e-12 y 1e-9 |
| Clavo horizontal por un círculo en arcilla, por la API | momentos a mano | 1e-12 y 1e-9 |

## 4. Límites

- `q` es igual en todo el bulbo. En capas de suelo distintas, o en una geomalla bajo un talud, se da el menor.
- La cabeza (punzonamiento y flexión del paramento, y las tuercas) no se calcula: es un dato. El clavo no resiste flexión ni cortante.
- La fuerza entra entera en la rebanada donde el clavo corta la superficie. Con clavos fuertes, Spencer y Morgenstern-Price suelen avisar de tracción entre rebanadas: en un muro de 8 m con cinco clavos, Bishop dio 1,610 y Spencer 1,615 en el mismo círculo, el segundo con avisos.
- Por metro de talud: las fuerzas de un clavo se dividen por su separación horizontal.
- Las fases de excavación se calculan como taludes distintos.
