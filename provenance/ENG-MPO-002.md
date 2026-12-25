# Bitácora de sala limpia · ENG-MPO-002

- Ticket / PR: MAM-1055, mampostería con las fuerzas del análisis. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: `masonry_design` en `engine-input/1` y en `results/1`, y `engine_design::masonry::demand`. Los modos, las diagonales y el muro que se dobla son los de ENG-MPO-001, sin cambios.
- Fuentes permitidas usadas: ninguna. Es estática.
- Derivaciones propias: las de las secciones 1 a 3.
- Código de terceros copiado: ninguno.
- Validación: `crates/engine-design/tests/masonry_demand.rs` y `crates/engine-api/tests/masonry_design.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Una sección en su plano

Una sección con axil `N`, cortante `V` y momento `M` es la base de un machón de altura `a = |M/V|` sin nada en su cabeza. Los modos de ENG-MPO-001 dan el cortante que resiste ese machón. Deslizamiento y diagonal se comparan con `V`. Aplastamiento y vuelco son momentos, `N (L − N/(f t))/2` y `N L/2`, que no dependen de `a`: se comparan con `M`, así que una sección con momento y sin cortante también se comprueba.

El axil solo se compara con `f L t` y el factor del aplastamiento. Una tracción sin barras no la resiste nada.

## 2. Fuera de su plano

La banda entre forjados lleva en sus extremos los momentos del análisis, `m₀` y `m₁`, y la presión uniforme que equilibra sus cortantes. De `m'' = −p`,

```text
p = −(m'(h) − m'(0)) / (h L),   m' = Vz en My,  −Vy en Mz
```

La compresión es la media de los dos extremos, que lleva la mitad del peso. La forma doblada la resuelve `slender::Strip`, con la rigidez que pierde al abrirse. Con carga que no es uniforme, `p` conserva el cortante total, no el momento de en medio.

## 3. Espectro

En un sitio, cada axil va con sus dos momentos y con el mayor cortante de los dos extremos. En los dos extremos de un muro no se conoce qué estados coinciden, y se prueban todas las parejas. Las dos cosas quedan del lado seguro.

## 4. Comprobaciones

| Qué | Contra qué | Diferencia |
| --- | --- | --- |
| Voladizo de una barra | Peso, cortante, bloque comprimido y vuelco a mano | 10⁻⁹ |
| Cinco muros, de barra, banda y grupo, uno con castillos y un dintel con tirante, en tres combinaciones con viento en los dos sentidos | `piers` de `masonry` con las fuerzas copiadas de los resultados, estación a estación | 10⁻⁹ |
| Los dos machones de un muro de láminas con un hueco | Cortante, peso y vuelco de todas las cargas de encima | 10⁻⁹; el vuelco, 10⁻⁶ |
| Muro entre forjados con momento arriba y viento | `slender_walls` de `masonry` con la excentricidad y la presión a mano | 10⁻⁶; misma combinación |
| Diagonales de un relleno | `infills` de `masonry` y el axil de cada barra | 10⁻⁹ |
| Espectro con dos direcciones | Recorrido aparte de todas las ternas de los dos extremos | 10⁻⁹ |

## 5. Límites

- La sección es rectangular, con el eje de la barra o de la banda en el centro de su longitud. Los muros en T o en L se dividen.
- No se comparan juntos el plano y fuera del plano.
- La rigidez del modelo no cambia al agrietarse; las diagonales de un análisis lineal también tiran, y `tension` lo dice.
- `out_of_plane` parte de fuerzas de primer orden.
