# Bitácora de sala limpia · ENG-ANL-008

- Ticket / PR: MAM-1055, fuerzas de barra en P-Delta con gravedad y lateral juntas. Sin PR.
- Autor: Amp, modelo Claude Opus 5.6 · 2026-12-22 (America/Guayaquil).
- Rol: implementador.
- Contrato implementado: `element/1` gana `Element::geometric_recover`, con implementación por defecto. `results/1` conserva su estructura: P-Delta llena `combinations`, que antes quedaba vacío.
- Fuentes permitidas usadas: el código y las bitácoras de este repositorio, en especial `ENG-ANL-003`, `ENG-ANL-007`, `ENG-ELM-007` y `ENG-LOAD-003`. No se abrió ningún libro, artículo ni página externa.
- Derivaciones propias: las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, en `crates/engine-api/tests/pdelta_total.rs` y `pdelta_diaphragm.rs`, y en `crates/engine-analysis/tests/diaphragm.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Solución conjunta

El caso lateral de `ENG-ANL-003` no incluye la gravedad, y sumarle la gravedad lineal deja fuera la amplificación de la flexión que producen las cargas verticales. Con Kg formada por el axil de la gravedad se resuelve

`(K + Kg) u = F_g + F_l`,

con los desplazamientos prescritos una sola vez. Se usa la factorización de K + Kg que ya comprobaba la estabilidad, con una pasada de refinado. No hay iteraciones ni otra factorización. El axil de Kg no se actualiza con el caso lateral.

## 2. Acciones y diagramas de una barra

Las acciones de extremo son `(K_e + Kg_e) u − f`, en los ejes de la barra sin deformar. El equilibrio del tramo [0, x] en la posición deformada da, con el axil de referencia N,

`Mz(x) = −Mz_i + Vy_i x + ∫₀ˣ N v′ ds + cargas`, `My(x) = −My_i − Vz_i x − ∫₀ˣ N w′ ds + cargas`.

v y w son las mismas funciones de forma que integran Kg, con cortante y giros liberados. Por eso el momento calculado desde i coincide en j con la acción de extremo: es el trabajo de Kg u en un giro rígido, `∫N v′ dx`. Para N constante la integral es `N (v(x) − v_i)`; la parte que varía usa los mismos tramos y puntos de Gauss que Kg.

El máximo del momento está donde se anula el cortante normal al eje deformado, `V − N v′`, y no donde se anula V. Las secciones críticas usan ese cortante.

Una cercha no tiene flexión: su resultado es el axil, a lo largo de su eje girado. Un lecho Winkler no tiene Kg propia. Los brazos rígidos conservan el criterio de `ENG-ELM-007`: las acciones son las de los extremos de la parte deformable.

**Equilibrio.** El balance nodal de `CaseResults::recover` se repite con K + Kg y el mismo límite de 1e-9. Las fuerzas de barra de ese balance salen de `loaded_geometric_stiffness`, la matriz que se ensambló.

## 3. Reacción de un maestro apoyado

P-Delta calculaba las reacciones del caso lateral sin proyectar los diafragmas. Con el nudo maestro apoyado faltaba lo que transmiten los esclavos: en un marco de cuatro columnas la suma daba 5 134 N para una carga de 10 000 N. Ahora usa la misma función que el estático. Sin diafragmas, o con el maestro libre, el resultado no cambia.

## 4. Comprobaciones

k² = P/EI y P_E = π²EI/L². Error relativo del momento máximo, igual en 2D y 3D:

| Modelo | P/P_E | 1 barra | 2 | 4 | 8 |
| --- | --- | --- | --- | --- | --- |
| Voladizo, H tan(kL)/k | 0,05 | −5,7e-5 | −4,3e-6 | −2,8e-7 | −1,7e-8 |
| Voladizo | 0,2 | −1,7e-2 | −1,2e-3 | −8,0e-5 | −5,0e-6 |
| Apoyada, q(sec(kL/2) − 1)/k² | 0,1 | −2,2e-2 | −9,3e-5 | −5,9e-6 | −3,7e-7 |
| Apoyada | 0,3 | −7,9e-2 | −1,1e-3 | −6,8e-5 | −4,3e-6 |

El orden es 4. Con una sola barra y carga en su longitud el error es mayor, porque las funciones de forma no incluyen la flecha de esa carga entre nudos. Esa barra debe partirse; `docs/V1.md` lo indica.

- **Modelos al azar.** 120 columnas oblicuas en 2D y 3D con cargas repartidas, variables y puntuales, cortante y temperatura. Cinco no dieron resultado: en cuatro no convergió el caso lateral y una era inestable. En las demás el momento calculado desde i cierra en j con 1,9e-13 relativo. La mayor diferencia de los máximos frente a 32 barras es 3,7e-3, 7,7e-4 y 1,7e-4 con 4, 8 y 16.
- **Edificio E3 con diafragmas.** El momento de vuelco de las reacciones iguala al de las cargas más peso por desplazamiento, con 3e-13 del peso total.
- **Brazos oblicuos.** Frente a barras 100 y 1000 veces más rígidas, 2,4e-3 y 2,4e-4.
- **Cercha con temperatura en los dos casos.** Desplazamiento y axiles iguales a los de la solución cerrada.

Tiempo en un edificio de 2100 nudos: 2,7 s antes y 4,0 s ahora, con las fuerzas de todas las barras en el resultado.

## 5. Huellas

El caso lateral conserva sus bytes en dos edificios de 144 y 2100 nudos. Cambian los documentos completos de P-Delta, que ahora llevan la entrada nueva: los casos `pdelta` y `pdelta-inclined` de `docs/DETERMINISM.md` y sus goldens del CLI. `docs/validation-report/fixtures/val032/index.json` guarda el SHA-256 de `pdelta.rs` y se editó solo esa entrada.
