- MAM-79: `mamut_engine.run` lee el resultado del motor sin volver a validarlo
  contra el schema, y los accesos a `Results` ya no revalidan toda la entrada.
  En un estático de 250 nudos `run` baja de 431 a 127 ms. `Results.from_json`
  conserva la validación completa y tarda menos de la mitad.
