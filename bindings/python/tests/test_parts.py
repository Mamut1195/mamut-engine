"""Partes del motor usadas sin crear un modelo, contra soluciones cerradas."""
import math
import typing
import unittest

import mamut_engine as engine
from mamut_engine import elements, linalg, materials, soils, units


def entries(dense):
    found = [(i, j, v) for i, row in enumerate(dense) for j, v in enumerate(row) if v]
    return tuple(zip(*found))


class PartsTest(unittest.TestCase):
    def close(self, actual, expected, tolerance=1e-9):
        self.assertLessEqual(abs(actual - expected), tolerance * abs(expected))

    def test_one_element_and_the_solver_give_a_cantilever(self):
        e, inertia, length, load = 200e9, 8e-5, 4.0, 12e3
        beam = elements.frame2d(E=e, A=0.01, I=inertia, rho=7850)
        ends = [(0, 0), (length, 0)]
        self.assertEqual(beam.dofs, ["Ux", "Uy", "Rz"])
        k = beam.stiffness(ends)
        self.close(k[1][1], 12 * e * inertia / length**3)
        free, = linalg.solve(3, entries([row[3:] for row in k[3:]]), [[0, -load, 0]])
        self.close(free[1], -load * length**3 / (3 * e * inertia))
        self.close(beam.forces(ends, [0, 0, 0, *free])[2], load * length)
        self.close(beam.uniform_load(ends, (0, -3.0))[1], -3.0 * length / 2)
        mass = beam.mass(ends)
        self.close(sum(mass[i][j] for i in (1, 4) for j in (1, 4)), 7850 * 0.01 * length)
        self.close(beam.geometric_stiffness(ends, [0, 0, 0, 1e-3, 0, 0])[1][1],
                   6 / 5 * e * 0.01 * 1e-3 / length / length)

    def test_other_elements(self):
        ends = [(0, 0, 0), (0, 0, 2)]
        column = elements.frame3d(E=200e9, G=80e9, A=0.01, J=1e-6, Iy=9e-5, Iz=2e-5,
                                  orientation=(1, 0, 0))
        self.close(column.stiffness(ends)[0][0], 12 * 200e9 * 9e-5 / 8)
        self.close(column.stiffness(ends)[1][1], 12 * 200e9 * 2e-5 / 8)
        self.assertIsNone(column.mass(ends))
        self.close(elements.truss(E=200e9, A=0.01).stiffness(ends)[2][2], 1e9)
        slab = elements.shell(E=30e9, nu=0.2, thickness=0.2)
        corners = [(0, 0, 0), (3, 0, 0), (3, 2, 0), (0, 2, 0)]
        self.close(sum(slab.uniform_load(corners, (0, 0, -5e3))[2::6]), -30e3)
        for wrong in (lambda: slab.stiffness(ends), lambda: elements.truss(E=-1, A=1)):
            self.assertRaises(engine.InvalidInputError, wrong)

    def test_steel_unloads_and_yields_again(self):
        steel = materials.steel_bilinear(E=200e9, fy=420e6, b=0.01)
        up = 420e6 + 2e9 * (0.004 - 0.0021)
        for actual, expected in zip(steel.path([0.004, 0.003, -0.004]),
                                    (up, up - 200e6, -up)):
            self.close(actual, expected)
        self.assertEqual(materials.elastic(2.0).respond(3.0), (6.0, 2.0, []))
        self.assertEqual(materials.multilinear([(-1, -5), (0, 0), (1, 5)],
                                               "tension_only").path([-0.5, 0.5]), [0, 2.5])

    def test_moment_curvature_starts_as_a_cracked_elastic_section(self):
        width, height, area, depth, fc = 0.3, 0.5, 1.5e-3, 0.45, 25e6
        concrete, steel, curvature = 1000 * fc, 200e9, 1e-5  # Initial modulus: 2 fc / 0.002.
        ratio = steel / concrete * area / width
        axis = -ratio + math.sqrt(ratio**2 + 2 * ratio * depth)
        inertia = width * axis**3 / 3 + steel / concrete * area * (depth - axis)**2
        section = dict(width=width, height=height, bars=[(area, height / 2 - depth)], fc=fc,
                       hoop_ratio=0.01, core_width=0.25, hoop_spacing=0.1, E=steel, fy=420e6,
                       b=0.0)
        first, last = materials.moment_curvature(curvatures=[curvature, 0.03], **section)
        self.close(first, concrete * inertia * curvature, 0.02)
        block = area * 420e6 / (fc * width)
        self.assertTrue(area * 420e6 * (depth - block) < last < area * 420e6 * depth)

    def test_solver_finds_the_modes_of_a_chain(self):
        for n in (5, 300):  # Dense and sparse routes.
            chain = ([*range(n), *range(n - 1), *range(1, n)],
                     [*range(n), *range(1, n), *range(n - 1)],
                     [2.0] * n + [-1.0] * (2 * n - 2))
            unit = (range(n), range(n), [1.0] * n)
            values, vectors = linalg.lowest_modes(n, chain, unit, 3)
            for i, value in enumerate(values, 1):
                self.close(value, 2 - 2 * math.cos(i * math.pi / (n + 1)), 1e-8)
            self.close(sum(v * v for v in vectors[0]), 1.0)
        with self.assertRaises(engine.Unstable):
            linalg.solve(2, entries([[1, -1], [-1, 1]]), [[1, 0]])
        with self.assertRaises(engine.InvalidInputError):
            linalg.solve(2, ([0, 1, 1], [0, 1, 0], [2, 2, 1]), [[1, 0]])

    def test_soils(self):
        layers = [soils.Layer(thickness=5, gamma=18, gamma_sat=20)]
        point = soils.vertical_stress(layers, [0, 5], water_depth=1)[1]
        self.close(point.effective, 18 + 20 * 4 - 9.81 * 4)
        self.close(soils.vertical_stress(layers, [5])[0].effective, 90)
        height, mv, k = 4.0, 5e-4, 1e-9
        time = 0.2 * (height / 2)**2 / (k / (mv * 9.81))
        middle, last = soils.consolidation([soils.ClayLayer(height, mv=mv, k=k, elements=40)],
                                           100, [time, 40 * time])
        degree = 1 - sum(8 / ((2 * i + 1) * math.pi)**2
                         * math.exp(-((2 * i + 1) * math.pi / 2)**2 * 0.2) for i in range(50))
        self.close(middle.degree, degree, 0.01)
        self.close(last.settlement, mv * 100 * height, 1e-6)

    def test_units(self):
        for system in typing.get_args(units.UnitSystem):
            self.assertEqual(tuple(units.table(system)), typing.get_args(units.Quantity))
        self.assertEqual(units.table("N-mm")["density"], "t/mm³")
        self.close(units.convert(250, "kgf/cm2", "MPa"), 24.516625)
        self.close(units.convert(units.read("1 kip", "force", "tonf-m"), "tonf", "lbf"), 1000)
        self.close(elements.frame2d(E=units.read("200 GPa", "stress"), A=1, I=1)
                   .stiffness([(0, 0), (4, 0)])[0][0], 50e9)
        for call in (lambda: units.convert(1, "kN", "kPa"), lambda: units.convert(1, "x", "m"),
                     lambda: units.read("1 m", "force")):
            self.assertRaises(engine.InvalidInputError, call)


if __name__ == "__main__":
    unittest.main()
