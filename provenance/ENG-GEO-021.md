# Bitácora de sala limpia · ENG-GEO-021

- Ticket / PR: MAM-1055, los otros muros de `retainingWalls`: de gravedad, con contrafuertes, con tirantes y de sótano. Sin PR.
- Autor: Amp, subagente · 2026-12-27.
- Rol: implementador.
- Contrato implementado: en `engine-geo`, `retaining::{Course, Counterforts, Tie, TopLoad, joint}`, `retaining::panel`, `retaining::propped` y `earth_pressure::basement`; en `engine-input/1`, `courses`, `counterforts`, `ties`, `top_load`, `joints` y el método `intermediate` de cada muro, y la lista `propped_walls`; en `results/1`, `joints`, `counterforts` y `propped_walls`. También en TOML, Rust y Python.
- Fuentes permitidas usadas: las de la sección 6.
- Derivaciones propias: las de las secciones 1 a 5.
- Código de terceros copiado: ninguno. No se añade ninguna crate.
- Validación: a mano, con soluciones exactas y con elementos finitos propios, en `crates/engine-geo/tests/{retaining,propped}.rs` y `crates/engine-api/tests/retaining_walls.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Hiladas y secciones sin armar

Un muro de gravedad es una pila de rectángulos, cada uno entero sobre el de abajo. El suelo entre la espalda de una hilada y el plano vertical del talón descansa en los peldaños: pesa sobre la base y, en una junta, solo cuenta el que está sobre la sección. El empuje del alzado actúa en vertical, como en [ENG-GEO-014](ENG-GEO-014.md).

En una junta de canto `t`, con compresión `N` y momento `M`, `e = M/N`:

```text
entera:  σ = N/t ± 6M/t²
abierta: si |e| > t/6, a = t/2 − |e|, longitud 3a, σ = 2N/(3a)
```

Con `tension` se comprueba entera; sin ella, abierta. Si la fuerza sale de la sección, el caso va a `unstable`. El cortante resiste `μN + c·longitud comprimida`.

## 2. Tirantes y carga en coronación

El tirante tiene la fuerza que da quien llama. Entra en la base y en toda sección bajo su cabeza, con su inclinación, y aplicada en la cara delantera. No se calcula cuánto tira al moverse el muro, porque depende de una rigidez que el método no tiene.

## 3. Contrafuertes

La estabilidad cuenta por metro el peso medio de los contrafuertes en lugar del suelo que ocupan.

El alzado y el talón son placas de Kirchhoff empotradas en dos contrafuertes y en su encuentro, y libres en el cuarto borde. Ritz con polinomios que cumplen los empotramientos: 12 pares a lo ancho y 20 a lo alto. El talón lleva entre contrafuertes el suelo solo, sin el peso medio de estos, menos la presión del terreno.

En la esquina de un borde empotrado con el libre, el momento elástico crece sin límite. Se da la media sobre 0,1 del lado menor. Con 7×14 polinomios el momento de esquina erraba un 2 %.

Un contrafuerte se da como una ménsula en T: momento, cortante y compresión de una separación entera a cada altura, y lo que tiran de él el alzado y el talón por metro, `p·(s − t)`.

## 4. Muros sujetos

Viga continua sobre apoyos que no se mueven, con canto por tramos y pie empotrado o articulado. Se resuelve por fuerzas: las reacciones anulan el giro y el desplazamiento de cada apoyo, con integrales de Gauss exactas para presión lineal por tramos. La carga de un forjado con excentricidad entra como un par. Los momentos máximos se buscan donde el cortante se anula.

La base suma el muro, la zapata, el suelo y la sobrecarga del vuelo trasero y la subpresión. Con `slab` una solera toma la fuerza horizontal en el pie.

## 5. Empuje entre activo y reposo

`K = Ka + r·(K0 − Ka)` por capa, con `r` de quien llama. El motor no lo saca del desplazamiento: esas curvas son de normas y dependen del suelo.

## 6. Sismo en sótanos

No hay un método aceptado por todos. Se eligen uno o varios por su autor, y cada caso con sismo se calcula una vez con cada uno.

| Método | Fuerza añadida | Altura | Cuándo sirve |
| --- | --- | --- | --- |
| Wood (1973) | `kγH²` | 0,6H | muro rígido sobre roca o terreno muy firme; cota superior |
| Ostadan (2005) | `½γH²·Ψ·Sa`, `Ψ = 2/√((1−ν)(2−ν))` | ≈ 0,6H | caja rígida sobre terreno firme |
| Seed y Whitman (1970) | `⅜kγH²` | de ½H a ⅔H | muro que cede; inseguro si el muro es rígido y el terreno firme |
| Mononobe-Okabe | el de [ENG-GEO-014](ENG-GEO-014.md) | de ⅓H a ⅔H | como el anterior |
| Candia y Sitar (2013) | `½·0,68k·γH²` | ⅓H | sótano sobre suelo que se mueve con él; no sobre roca |

Fuentes leídas:

- Candia y Sitar (2013), UCB GT 13-02, en extractos del buscador: https://escholarship.org/uc/item/87q2b3b0. Da `0,68·PGA/g` como cota del 95 % en sótanos, una resultante a 0,33H y una media de un tercio de Wood.
- Lew y otros (2010), SEAOC, en extractos: https://calgeo.memberclicks.net/assets/docs/2010-technical-paper-seaoc-lew-et-al-final-rev1.pdf. Da `⅜k` a 0,6H y `kγH²` a 0,6H.
- Al Atik y Sitar (2008), PEER, en extractos: https://peer.berkeley.edu/sites/default/files/web1_peer8104_atiksitar.pdf. Da Seed-Whitman entre ½H y ⅔H, y Wood a 0,58H.
- Ostadan (2005), en extractos de https://pdfcoffee.com/seismic-lateral-earth-pressure-pdf-free.html: los coeficientes del polinomio, su área 0,744 y `Ψ = 1,897` con `ν = 1/3`.

No leídos: los originales de Wood (1973), Seed y Whitman (1970) y Mikola y Sitar (2013).

## 7. Comprobaciones

| Prueba | Referencia | Error medido o tolerancia |
| --- | --- | --- |
| Tres hiladas con suelo, sobrecarga, carga y tirante | a mano | 1e-12 |
| Junta entera, abierta y con tracción | a mano | 1e-9 |
| Tirante y carga en base y alzado | a mano | 1e-9 |
| Peso de contrafuertes | a mano | 1e-12 |
| Placa de tres bordes, tres proporciones | elementos finitos ACM propios, malla 160×160 | < 1 % |
| Placa muy alta y muy ancha | viga biempotrada y ménsula | 1 % y 0,3 % |
| Fuerzas de un contrafuerte y tirón del talón | a mano | 1e-9 y 1e-6 |
| Triángulo con pie empotrado: `wL/10`, `wL²/15`, `wL²/(15√5)` | fórmula exacta | 1e-9 |
| Dos vanos, canto variable, par en coronación | fórmula exacta | 1e-9 |
| Sótano con forjado excéntrico, zapata y deslizamiento | a mano | 1e-9 |
| Fuerza total de cuatro métodos de sismo | fórmula de cada autor | 1e-9 |
| Área de Ostadan 0,744 y `Ψ` 1,897 | extractos citados | 2e-3 y 1e-3 |

La malla de 160 difiere de la de 80 en menos de un 0,3 %.

## 8. Límites

- Hiladas: la junta es horizontal, y el muro, vertical. Un muro de gaviones inclinado se calcula en vertical, del lado seguro.
- Contrafuertes: placa de canto constante; con canto variable en el alzado, sus momentos son los de la rigidez constante. El último vano, con un borde libre, no se calcula. `ties` y `counterforts` no se combinan: la fuerza puntual pide otra solución de placa.
- La puntera sigue siendo una ménsula, y las secciones de contrafuertes y placas se comparan en `concreteSections` con estas fuerzas.
- Muros sujetos: apoyos sin movimiento y terreno horizontal. El suelo no se descarga cuando el muro flecta. Las fases de excavación se calculan en `sheetWalls`.
- La capacidad portante bajo un muro sujeto se pide a `footings` con las fuerzas del pie, porque la zapata puede no ser corrida.
- Sismo en sótanos: sin inercia de los forjados, licuefacción ni agua que se mueve. Con capas se usa el peso medio.
