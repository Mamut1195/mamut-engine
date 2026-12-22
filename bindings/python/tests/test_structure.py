"""Modelos escritos con funciones, contra Rust y contra soluciones cerradas."""
import math
import unittest

import mamut_engine as engine


def building() -> engine.Structure:
    """El mismo modelo que building() en crates/engine-api/tests/structure.rs."""
    s = engine.Structure()
    for id, *xyz in ((1, 0, 0, 0), (2, 6, 0, 0), (3, 6, 5, 0), (4, 0, 5, 0), (5, 0, 0, 3),
                     (6, 6, 0, 3), (7, 6, 5, 3), (8, 0, 5, 3), (9, 9, 0, 0)):
        s.node(id, xyz)
    s.material("concrete", E=25e9, G=10e9)
    s.section("column", A=0.16, J=3.6e-3, Iy=2.1e-3, Iz=2.2e-3)
    s.section("brace", A=2e-3)
    for i in range(1, 5):
        s.member(i, (i, i + 4), "column", "concrete")
    s.member(5, (5, 6), "column", "concrete", offset_i=(0.2, 0), offset_j=(-0.2, 0),
             release_j=(False, True, True))
    s.member(6, (8, 7), "column", "concrete", orientation=(0, 1, 1))
    s.truss(7, (9, 6), "brace", "concrete")
    s.shell(8, (5, 6, 7, 8), 0.2, "concrete", axis=(1, 0))
    s.spring(9, (3,), "Rz", 1e6)
    s.fixed(1, 2)
    s.pinned(4, 9)
    s.support(3, ("Ux", "Uy", "Uz"))
    s.node_load("dead", 7, fz=-5e4, my=1e3)
    s.uniform_load("dead", 5, (0, 0, -8e3))
    s.surface_load("dead", 8, (0, 0, -4e3))
    s.trapezoidal_load("live", 6, (0.25, 0.75), (0, 0, 0), (0, 0, -6e3))
    s.point_load("live", 5, 0.5, fz=-2e4, my=3e3)
    s.temperature_load("live", 6, 1e-5, 20, gradient=(0, 15))
    s.combination("U", {"dead": 1.25, "live": 1.5})
    return s


class StructureTest(unittest.TestCase):
    def close(self, actual, expected, tolerance=1e-9):
        self.assertLessEqual(abs(actual - expected), tolerance * abs(expected))

    def test_document_is_the_one_that_rust_builds(self):
        s = building()
        results = s.static_linear()
        model = s.model({"method": "linearStatic"})
        self.assertEqual(results.to_json(), engine.run(model).to_json())
        s.settlement(4, "Rx", 1e-4)
        self.assertEqual(s.model({"method": "linearStatic"}).input_sha256,
                         "663d7269253b113f4e33be6aefe04ad0a297612cff9af5fd8fe8411d3ad4d432")
        case = results.case("dead")
        self.assertEqual([n.data for n in case.nodes], results.to_dict()["cases"][0]["nodes"])
        self.assertEqual(case.shell(8).points[0],
                         tuple(case.data["shells"][0]["points"][0]["resultants"]))
        self.close(results.combination("U").node(7).uz,
                   1.25 * case.node(7).uz + 1.5 * results.case("live").node(7).uz)

    def test_beam_in_the_plane(self):
        load, length, modulus, inertia = 12e3, 4.0, 200e9, 8e-5
        s = engine.Structure(dim=2)
        s.node(1, (0, 0))
        s.node(2, (length, 0))
        s.material("steel", E=modulus)
        s.section("beam", A=0.01, I=inertia)
        s.member(1, (1, 2), "beam", "steel", release_i=(True, True, False))
        s.fixed(1)
        s.node_load("Q", 2, fy=-load)
        case = s.static_linear().case("Q")
        self.close(case.node(2).uy, -load * length**3 / (3 * modulus * inertia))
        self.close(case.node(1).reactions[5], load * length)
        self.close(max(map(abs, case.member(1).range("Mz"))), load * length)
        for missing in (lambda: case.node(9), lambda: case.shell(1),
                        lambda: case.member(1).range("M")):
            self.assertRaises(KeyError, missing)

    def test_every_analysis(self):
        parts, length, stiffness, mass = 8, 4.0, 2e6, 500.0
        critical = math.pi**2 * stiffness / (4 * length**2)
        s = engine.Structure(dim=2)
        s.material("m", E=2e10)
        s.section("s", A=1.0, I=1e-4)
        for i in range(parts + 1):
            s.node(i + 1, (0, length * i / parts))
            if i:
                s.member(i, (i, i + 1), "s", "m")
        s.fixed(1)
        s.node_load("G", parts + 1, fy=-critical)
        s.node_load("H", parts + 1, fx=1e3)
        a = math.pi / 2 * math.sqrt(0.3)
        tip = 1e3 * length**3 / (3 * stiffness) * 3 * (math.tan(a) - a) / a**3
        total = s.p_delta(("G", 0.3), "H").combination("pDelta")
        self.close(total.node(parts + 1).ux, tip, 1e-4)
        self.assertRaises(engine.InvalidInputError, s.buckling, "G", 1)
        s.allow_experimental()
        self.close(s.buckling("G", 1).buckling_modes[0].factor, 1.0, 1e-4)
        s.mass(parts + 1, ux=mass)
        k = 3 * stiffness / length**3
        mode, = s.modal(1).modes
        self.close(mode.period, 2 * math.pi * math.sqrt(mass / k))
        spectrum = s.response_spectrum(1, [((1, 0), [(0, 3.0), (10, 3.0)])], damping=0.05)
        self.close(spectrum.envelopes[-1].base_shear, 3.0 * mass)
        self.close(spectrum.envelopes[-1].nodes[-1].ux, 3.0 * mass / k)

    def test_errors_keep_the_engine_code(self):
        s = engine.Structure(dim=2)
        s.node(1, (0, 0))
        s.node(2, (1, 0))
        s.material("m", E=1.0)
        s.section("s", A=1.0, I=1.0)
        s.member(1, (1, 2), "s", "m")
        s.node_load("Q", 2, fy=1.0)
        with self.assertRaises(engine.Unstable) as caught:
            s.static_linear()
        self.assertTrue(caught.exception.entities)
        s.node_load("Q", 2, fy=math.nan)
        self.assertRaises(engine.InvalidInputError, s.static_linear)


if __name__ == "__main__":
    unittest.main()
