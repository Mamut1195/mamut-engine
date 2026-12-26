# Bitácora de sala limpia · ENG-SEC-015

- Ticket / PR: MAM-1055, abolladura local del acero en secciones mixtas. Sin PR.
- Autor: Amp, subagente · 2026-12-26.
- Rol: implementador.
- Contrato implementado: `PlateField::buckling_against` (`steel/against.rs`) y `Section::with_slender_walls` (`section/local.rs`) de `engine-design`, y `local_buckling` en los perfiles de `concreteSections` y `concrete_design`.
- Fuentes permitidas usadas: ninguna leída para este ticket. El ancho eficaz de una placa abollada y la tensión crítica clásica de un cilindro son conocimiento general sin verificar en una fuente concreta.
- Derivaciones propias: todas las de este documento.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: analítica, con un problema de contacto resuelto aparte y con sumas de fibras propias, en `crates/engine-design/tests/local_buckling.rs` y `crates/engine-api/tests/slender_sections.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Pared contra un medio rígido

Una pared que toca hormigón solo puede salir hacia fuera. Abolla en bultos separados por zonas donde sigue apoyada. En el borde de un bulto se anulan la flecha, el giro y la curvatura: la última, porque la longitud del bulto es libre y hace mínima la carga.

Si la forma transversal es fija, la longitudinal cumple `D w⁗ + N w″ + c w = 0`. Con dos ondas de números `a` y `3a`, las tres condiciones dan

```text
w = 3 cos(ax) + cos(3ax) = 4 cos³(ax)
<w'²>/<w²> = 9/5 a²,   <w''²>/<w²> = 9 a⁴
```

- **Tubo redondo en anillos**: `N² = (10/3)² D c`, en vez de `4 D c`. La tensión crítica es 5/3 de la clásica `E t/(r √(3(1 − ν²)))`.
- **Placa entre apoyos simples con compresión uniforme**: `k = 10/3 + 2 = 16/3`, en vez de 4.
- **Demás placas**: la forma `cos³` a lo largo y la cúbica por franjas de `plate.rs` a lo ancho, con los bordes que se den. Se busca la longitud del bulto que da menos.

## 2. Corrección de la forma

Esa forma supone recto el frente de contacto, y su resultado es cota superior. Con flexión el frente se curva hacia el lado traccionado. Para medirlo se resolvió aparte el problema completo en dos dimensiones, con elementos bicúbicos, contacto unilateral en cada nudo y una iteración de potencias:

| Bordes (primero, el más comprimido) | Tensión del otro borde | `k` supuesta | `k` con contacto | Exceso |
| --- | --- | --- | --- | --- |
| Apoyado, apoyado | 1 / 0,5 / 0 | 5,333 / 7,094 / 10,437 | 5,333 / 7,084 / 10,326 | 0 / 0,1 / 1,1 % |
| Apoyado, apoyado | −0,5 / −1 | 18,08 / 32,82 | 17,12 / 29,48 | 5,6 / 11,3 % |
| Empotrado, empotrado | 1 / 0,5 / 0 | 10,013 / 13,309 / 19,478 | 9,985 / 13,253 / 19,214 | 0,3 / 0,4 / 1,4 % |
| Empotrado, empotrado | −0,5 / −1 | 32,83 / 57,34 | 31,17 / 52,32 | 5,3 / 9,6 % |
| Empotrado, apoyado | 0 / −0,75 | 16,48 / 43,85 | 16,07 / 39,41 | 2,6 / 11,3 % |
| Apoyado, empotrado | 0 / −1 | 13,16 / 32,89 | 13,11 / 30,65 | 0,4 / 7,3 % |
| Empotrado, libre | 1 / 0 / −0,25 | 1,769 / 8,373 / 21,19 | 1,748 / 7,826 / 17,88 | 1,2 / 7,0 / 18,5 % |
| Libre, empotrado | 0 / −1 / −3 | 2,212 / 2,918 / 6,435 | 2,197 / 2,904 / 6,064 | 0,7 / 0,5 / 6,1 % |

El motor divide su `k` por uno más una envolvente de esos excesos (`HELD`, `FAR_FREE` y `NEAR_FREE`), así que queda por debajo de todos. Con el otro borde a menos de −1, `k/(1 − ψ)²` ya no cambia, porque la parte traccionada no influye, y la corrección se mantiene en 15 %.

La referencia no cambia con el dominio cuando no hay tracción. Con flexión, varios bultos seguidos se ayudan y la bajan algo al alargarlo (de 10,0 a 11,3 % con ψ = −1 y de 10,2 a 11,3 % con −0,75, sin acabar de converger). Con el borde libre traccionado tampoco converge bien: la corrección sube allí a 37 %, cerca del pandeo de la placa sin hormigón, que siempre es cota inferior.

## 3. En la sección

Quien llama nombra las paredes del perfil y da de cada una su línea media, su espesor, sus bordes y su curva. En cada plano de deformaciones de la búsqueda de resistencia:

1. La tensión del acero en los dos extremos de la pared, con la deformación propia del perfil y el deslizamiento de su unión, da la mayor compresión y la relación entre ambas.
2. `k` sale de una tabla de 21 relaciones entre −9 y 1, que se calcula al montar la sección; `k/(2 − ψ)²` es suave y se lee por parábolas.
3. La esbeltez es `√(tensión/crítica)`, con la tensión que hay, no la de fluencia. La curva dice qué parte del ancho comprimido trabaja.
4. Se resta la franja que no trabaja, con las tensiones de ese plano. En un tubo redondo se resta la misma parte de toda la compresión del perfil.

`near_share` es lo que queda junto al extremo más comprimido cuando el otro no tiene compresión. Va hasta la mitad al igualarse los dos: con un valor fijo, un giro mínimo del eje cambiaría de extremo la parte mayor y el momento saltaría.

La unión parcial busca el deslizamiento con el perfil ya reducido.

## 4. Comprobaciones

| Caso | Referencia | Error |
| --- | --- | --- |
| 16 combinaciones de bordes y tensiones | Contacto completo de §2 | de 0 a 6 % por debajo |
| Tubo rectangular relleno de tres espesores, a los dos lados del límite de esbeltez | Áreas a mano | 1e-12 en axil y 1e-9 en momento |
| El mismo tubo esbelto, siete esfuerzos esviados de los dos signos | Resta de fibras propias, con `k` de cada pared | menos de 2e-4 de la compresión pura (tolerancia) |
| Losa sobre viga de alas desiguales, uniones del 35 y del 70 %, momento de los dos signos | Fibras y deslizamiento por bisección | menos de 3e-4 (tolerancia); 5e-6 en la primera |
| Tubo redondo, con hormigón y sin él | A mano | 1e-9 |
| Barra de `concrete_design` | La misma sección en `concreteSections` | 1e-9 |

Coste, en release: las tablas se calculan una vez por perfil con paredes. El ejemplo de cuatro secciones pasa de 2 a unos 150 ms, casi todo de las tablas. Sin `local_buckling` no cambia nada.

## 5. Límites

- Solo abollan las paredes que se nombran: el motor no las deduce del contorno.
- Los bordes son libres, apoyados o empotrados. El núcleo admite también un giro elástico (`Edge::Elastic`), que la entrada no expone.
- Tensiones normales. El cortante no reduce la tensión crítica de la pared.
- Servicio cuenta las paredes enteras y avisa con `share` menor que 1. Las flechas, tampoco las reducen.
- Las rótulas de capacidad usan el perfil entero, que es lo que más carga a lo demás.
- El tubo redondo abolla en anillos con la compresión mayor en todo el contorno, que con flexión es prudente.
- Una pared a la que la abolladura quita resistencia más deprisa de lo que crece su tensión da una superficie que puede no ser convexa. La búsqueda toma el punto de la dirección pedida.
