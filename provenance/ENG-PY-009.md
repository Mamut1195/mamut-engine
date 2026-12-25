# Bitácora de sala limpia · ENG-PY-009

- Ticket / PR: MAM-1055, métodos sin estructura desde Python, con tipos y unidades. Sin PR.
- Autor: Amp, subagente · 2026-12-25.
- Rol: implementador.
- Contrato implementado: anotación `unit` en `crates/engine-api/schemas/engine-input-1.json` y módulos de áreas de `mamut_engine`. No cambia qué documentos admite el motor ni ningún resultado.
- Fuentes permitidas usadas: las descripciones del propio esquema y los comentarios de `engine-api`, `engine-geo` y `engine-connections`, que dicen la unidad de cada campo. Ninguna fuente externa.
- Derivaciones propias: la comprobación de la sección 2.
- Código de terceros copiado: ninguno.
- Validación: analítica, en `bindings/python/tests/test_parts.py`.
- Comparación con oráculo: no.
- Declaración: "No consulté código fuente de OpenSees, Frame3DD, Stabileo ni derivados para este ticket."
- Revisor de sala limpia: PENDING.

## 1. Problema

`Structure.run` convertía los resultados al sistema de la estructura y leía las opciones en SI. Un pilote con `length: 12` y `axial: 300` pensado en kN se calculaba con 300 N, sin aviso. El esquema decía las unidades solo en prosa, así que no se podía convertir la entrada sin adivinar.

## 2. Unidad de cada número

`unit` tiene la unidad del SI, `"1"` si no hay, o una por columna. Dos campos no caben en eso:

- La rigidez y la curva de una conexión son de un perno (N) o del área de garganta de una soldadura (Pa). La definición dice `given` y quien la usa pone la unidad junto a su `$ref`. Lo mismo hacen las longitudes de pandeo y sus factores.
- La rigidez de un resorte de `steel_support` depende de `movement`: N/m, N·m/rad o N·m³.

El calor de `solids` lleva W o J. Esas unidades son iguales en todos los sistemas, como ya lo eran en los resultados, así que esos números no se convierten.

`scripts/generate-fields.py --check` falla si un número de un método de `AREAS` no tiene unidad, si cambia entre variantes con el mismo nombre o si las columnas no cuadran.

Una unidad mal puesta daría un resultado falso sin error. Para encontrarla se usa la homogeneidad dimensional: en un sistema coherente, con masa = fuerza·tiempo²/longitud, los mismos números de entrada tienen que dar los mismos números de salida. Cada ejemplo se calculó en SI, kN-m, N-mm y kip-in, y además con variantes que usan los campos que los ejemplos no traen. La prueba cubre a la vez la entrada y las vistas de los resultados. Quedan fuera, porque su método lleva dentro una presión o una unidad: las correlaciones de licuefacción, que tienen una prueba propia, y la capacidad por el SPT.

En `solids`, los números del calor se cambian a mano según las leyes de escala: con longitudes 1000 veces menores, las temperaturas son las mismas si la conductividad se divide por 10⁶ y el coeficiente de superficie y el flujo, por 10³. El espesor se da siempre, porque el de `plane_strain` sin dar es 1 m en cualquier sistema.

Diferencias que no son de unidades: al convertir 0,5 m a pulgadas y volver, el redondeo puede añadir un tramo a la malla de una pantalla o de un pilote, y cambia el momento menos del 0,3 %; y la búsqueda del círculo crítico de un talud acaba en otro círculo, con el factor distinto en menos del 0,03 %.
