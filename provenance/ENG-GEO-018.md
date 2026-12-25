# Bitácora de sala limpia · ENG-GEO-018

- Ticket / PR: MAM-1055, geotecnia sin elementos finitos: taludes. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: módulo `slope` de `engine-geo`. Sin conexión todavía con los formatos de entrada.
- Fuentes permitidas usadas: las de la tabla.
- Derivaciones propias: las de cada sección.
- Código de terceros copiado: ninguno. No se añade ninguna crate externa.
- Validación: soluciones exactas, sumas y búsquedas independientes, y cálculos a mano publicados, en `crates/engine-geo/tests/slope.rs`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

| Fuente | Qué se tomó |
| --- | --- |
| USACE EM 1110-2-1902 (2003), copia en <http://www.pdhonline.com/courses/c254/c254content.pdf>: apéndices C y F | Talud infinito (ecs. C-22 a C-30), profundidad de la grieta (ec. C-36), por qué hay que quitar la tracción, y los ejemplos F-10/F-11 y F-15/F-17. |
| Fredlund y Krahn, *Comparison of slope stability methods of analysis*, Can. Geotech. J. 14 (1977), <https://www.u-cursos.cl/ingenieria/2008/1/CI52T/1/material_docente/bajar?bajar=1&id=174084> | Cómo cada método es un caso del equilibrio de fuerzas o de momentos con `X = λ·f·E`, y los casos 1 y 3 de su tabla 2. El centro y el radio del círculo se leen de su figura 8 a través de <https://www.naro.go.jp/publicity_report/publication/archive/files/naro-se/nkou43-1.pdf>, que la reproduce. |
| Encuesta ACADS (Giam y Donald, 1989), problema 1(a), leída en <https://opengeorock.org/docs/verification/slope-benchmarks.html> | Geometría, suelo y factor de los árbitros, 1,00. El informe original no se pudo leer. Los resultados de programas de esa página no se usan. |

La corrección `f₀` de Janbu, el límite `mα < 0,2` de Whitman y Bailey y el bloque de Newmark son conocimiento general, sin leer en su fuente. `f₀` se contrastó con los valores corregidos de Fredlund y Krahn.

## 1. Taludes (`slope`)

### Terreno y rebanadas

El terreno son polígonos cerrados. Se corta en columnas verticales por todos sus vértices; dentro de cada una las aristas son rectas que no se cruzan, y ahí se comprueba que no haya huecos ni solapes. Las rebanadas se cortan donde la superficie de rotura cruza una capa o el nivel de agua, y donde cambia una carga. El peso, su momento, la inercia, la cohesión y la presión de poros se integran con cinco puntos de Gauss, en el ángulo si es un arco: con φ = 0 el círculo es exacto con cualquier número de rebanadas.

El agua por encima del terreno empuja sobre su superficie, también en paramentos verticales; el suelo pesa siempre su peso total. El sismo multiplica el peso del suelo con su agua, en el centro de cada peso. Un anclaje tira de la rebanada en cuya base cruza la superficie, limitado por el bulbo que queda detrás; activo entra entero y pasivo dividido por F. La grieta corta la superficie donde el terreno tiene esa profundidad, y su agua empuja la última rebanada.

### Métodos

Con `q = 1/F`, `mα = cos α + sen α·tan φ·q`, `C = (c − u·tan φ)·l·q` y V, H las cargas vertical y hacia el pie:

```text
Fellenius:            N = V cos α − H sen α;                 momentos respecto al eje
Bishop y Janbu:       N = (V − C sen α)/mα;                  momentos, o fuerzas horizontales
Morgenstern-Price:    N = (V + X − X' − C sen α)/mα,  X = λ·f·E
                      E' = [E + H − C cos α + p·(V + X − C sen α)]/(1 + p·λ·f'),  p = (sen α − tan φ·q·cos α)/mα
                      momento de E' respecto al centro de cada base; en el pie E' = 0 y momento = 0
```

Para cada λ se busca `q` con la fuerza sobrante nula, y λ con el momento sobrante nulo. La fuerza sobrante es negativa en `q = 0` si las cargas empujan hacia abajo, y tiende a infinito en el primer polo de `mα`; se busca la primera raíz desde cero, que es el mayor F, dentro de un intervalo que nunca se pierde. λ se tantea desde cero hacia los dos lados hasta 2 y se toma el cambio de signo más cercano a cero.

Avisos: tracción efectiva en la base, `mα < 0,2`, tracción entre rebanadas, y línea de empuje fuera de la masa donde la fuerza pasa del 0,1 % de la mayor.

### Búsquedas

Un círculo queda dado por sus dos extremos en el terreno y su abertura respecto a la cuerda, entre cero y la que lo pone vertical arriba: así todos los puntos de la malla son círculos con sentido. De la malla se refinan sus seis mínimos locales más bajos con búsqueda por patrones de Hooke y Jeeves. La poligonal se refina igual, moviendo vértices, siempre cóncava hacia arriba y sin admitir clases de aviso que el inicio no tuviera.

### Talud infinito y Newmark

El talud infinito es cerrado, con cohesión, presión de poros y sismo; la aceleración crítica se despeja. Newmark integra exactamente un registro lineal a trozos: la velocidad es cuadrática en cada tramo y la parada es su primera raíz.

### Comprobaciones

| Caso | Resultado |
| --- | --- |
| Círculo con φ = 0, `su` constante y creciente, contra 400 000 franjas | 2e-7 con 3 y con 50 rebanadas |
| Cuña plana con grieta con agua, `kh`, `kv`, anclaje activo o pasivo, bulbo, y vista desde los dos lados, contra su solución cerrada | 1e-9 en Janbu, Spencer y Morgenstern-Price |
| Talud sumergido con paramento vertical y dos suelos, contra el mismo en seco con pesos sumergidos | 1e-5 en Bishop y 2e-5 en Janbu |
| Fuerzas y momento de la solución completa contra el peso del polígono, con tres funciones `f` | 1e-9 y 1e-7 |
| EM 1110-2-1902, F-11: 1,33 | 1,322. La tabla redondea a kips y lista las anchuras en orden inverso |
| EM 1110-2-1902, F-17, con filtración y agua en el pie: 2,01 | 2,014 |
| Fredlund y Krahn, caso 1: 1,928; 2,080; 2,073; 2,076; Janbu corregido 2,041 | 1,928; 2,076; 2,072; 2,071; 2,022 |
| El mismo con `ru` = 0,25: 1,607; 1,766; 1,761; 1,764; 1,735 | 1,606; 1,759; 1,757; 1,757; 1,711 |
| ACADS 1(a), árbitros 1,00 | Bishop 0,985 y Spencer 0,984 |
| Círculo crítico contra una malla de 121 500 centros y radios con otro Bishop | por debajo de la malla, a menos de 0,3 % |
| Newmark: pulso rectangular cerrado; triángulo contra pasos pequeños | 1e-9 y 1e-5 |

La diferencia de 0,2 % a 0,4 % en Bishop con Fredlund y Krahn viene de la tracción de la cabecera: un cálculo aparte da 2,0756 con ella y 2,0818 sin ella, a los dos lados de 2,080.

Además, 5561 círculos al azar en tres suelos con agua, sismo y grieta (no se guardan): el mismo factor visto desde los dos lados, 2e-13; con 40 rebanadas y con 160, menos de 0,1 % en Bishop. En el 3 % de ellos Spencer no tiene solución: el momento sobrante no cambia de signo para ningún λ entre −2 y 2, y se da error.

### Límites

- Bishop y Fellenius en una poligonal piden un eje a quien llama, porque el resultado depende de él.
- No está el método riguroso de Janbu: supone la línea de empuje y a menudo no converge; Morgenstern-Price da el equilibrio completo.
- La cortante entre rebanadas no se compara con la resistencia del suelo.
- No hay red de filtración: el agua es una línea, con altura vertical o con flujo paralelo a ella. Tampoco desembalse rápido en etapas ni resistencia anisótropa.
- Las búsquedas son locales desde muchos puntos: ninguna garantiza el mínimo global.
