"""Depósitos: paredes cilíndricas, celdas rectangulares, flotación y el líquido en un sismo.

run no necesita una estructura: sus argumentos son los campos del método en el esquema, y sus
resultados se leen en tank_walls, tank_cells, tank_flotation, tank_liquids y elevated_tanks. Con
units, los números que recibe y los resultados van en ese sistema.
"""
from ._areas import tanks as run
from .views import (
    CaseValue as CaseValue,
    TankPeak as TankPeak,
    TankStation as TankStation,
    TankWall as TankWall,
    TankPanel as TankPanel,
    TankFilling as TankFilling,
    TankCells as TankCells,
    TankFlotation as TankFlotation,
    ImpulsiveMass as ImpulsiveMass,
    ConvectiveMass as ConvectiveMass,
    LiquidPressure as LiquidPressure,
    LiquidMotion as LiquidMotion,
    TankWave as TankWave,
    TankLiquid as TankLiquid,
    ElevatedMode as ElevatedMode,
    ElevatedMotion as ElevatedMotion,
    ElevatedTank as ElevatedTank,
)

__all__ = ["run", "CaseValue", "TankPeak", "TankStation", "TankWall", "TankPanel",
           "TankFilling", "TankCells", "TankFlotation", "ImpulsiveMass", "ConvectiveMass",
           "LiquidPressure", "LiquidMotion", "TankWave", "TankLiquid", "ElevatedMode",
           "ElevatedMotion", "ElevatedTank"]
