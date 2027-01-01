"""Modelos escritos con funciones, contra Rust y contra soluciones cerradas."""
import json
import math
from pathlib import Path
from typing import Any
import unittest
import warnings

import mamut_engine as engine
from mamut_engine import vibration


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


def building_in_millimeters() -> engine.Structure:
    """building() escrito a mano en N y mm, con algunos valores en su propia unidad."""
    s = engine.Structure(units="N-mm")
    for id, *xyz in ((1, 0, 0, 0), (2, 6000, 0, 0), (3, "6 m", 5000, 0), (4, 0, 5000, 0),
                     (5, 0, 0, 3000), (6, 6000, 0, 3000), (7, 6000, 5000, "300 cm"),
                     (8, 0, 5000, 3000), (9, 9000, 0, 0)):
        s.node(id, xyz)
    s.material("concrete", E="25 GPa", G=10e3)
    s.section("column", A=160e3, J="360000 cm4", Iy=2.1e9, Iz=2.2e9)
    s.section("brace", A="20 cm2")
    for i in range(1, 5):
        s.member(i, (i, i + 4), "column", "concrete")
    s.member(5, (5, 6), "column", "concrete", offset_i=(200, 0), offset_j=("-20 cm", 0),
             release_j=(False, True, True))
    s.member(6, (8, 7), "column", "concrete", orientation=(0, 1, 1))
    s.truss(7, (9, 6), "brace", "concrete")
    s.shell(8, (5, 6, 7, 8), 200, "concrete", axis=(1, 0))
    s.spring(9, (3,), "Rz", 1e9)
    s.fixed(1, 2)
    s.pinned(4, 9)
    s.support(3, ("Ux", "Uy", "Uz"))
    s.node_load("dead", 7, fz=-5e4, my="1 kN·m")
    s.uniform_load("dead", 5, (0, 0, -8))
    s.surface_load("dead", 8, (0, 0, "-4 kPa"))
    s.trapezoidal_load("live", 6, (0.25, 0.75), (0, 0, 0), (0, 0, -6))
    s.point_load("live", 5, 0.5, fz="-20 kN", my=3e6)
    s.temperature_load("live", 6, 1e-5, 20, gradient=(0, 0.015))
    s.combination("U", {"dead": 1.25, "live": 1.5})
    return s


class StructureTest(unittest.TestCase):
    def close(self, actual, expected, tolerance=1e-9):
        self.assertLessEqual(abs(actual - expected), tolerance * abs(expected))

    def test_profile_section_warps_and_takes_its_loads_on_the_flange(self):
        """Una I entre horquillas: con el alabeo aguanta más, y menos con la carga arriba."""
        shape = {"kind": "i_section", "height": 300, "flange_width": "15 cm",
                 "flange_thickness": 10.7, "web_thickness": 7.1}

        def beam(load_point=None, warping=None):
            s = engine.Structure(units="N-mm")
            s.material("steel", E=210e3, G=81e3)
            s.profile_section("I300", shape, Iw=warping)
            s.node(1, (0, 0, 0))
            s.node(2, (6000, 0, 0))
            s.member(1, (1, 2), "I300", "steel", orientation=(0, -1, 0), load_point=load_point)
            s.support(1, ("Ux", "Uy", "Uz", "Rx"))
            s.support(2, ("Uy", "Uz", "Rx"))
            s.point_load("p", 1, 0.5, fz=-1.0)
            s.allow_experimental()
            return s

        def holds(s, load):
            stage = {"id": "end", "time": 0.0, "add": [1],
                     "loads": [{"case": "p", "factor": load}]}
            try:
                s.staged_construction([stage], second_order=True)
            except engine.AnalysisError as error:
                self.assertEqual(error.code, "ENG-E-0006")
                return False
            return True

        document = beam(warping="0 mm6").model({"method": "linearStatic"}).to_dict()
        section = document["model"]["sections"][0]
        self.close(section["profile"]["flange_width"], 0.15)
        self.assertEqual(section["properties"], [{"name": "Iw", "value": 0.0}])
        found = []
        for s in (beam((150, 0)), beam(), beam((-150, 0)), beam(warping="0 mm6")):
            low, high = 1e3, 1e6
            while high > 1.01 * low:
                middle = (low * high) ** 0.5
                low, high = (middle, high) if holds(s, middle) else (low, middle)
            found.append(low)
        top, axis, bottom, bare = found
        self.assertLess(top, 0.85 * axis)
        self.assertLess(axis, 0.75 / 0.85 * bottom)
        self.assertLess(bare, 0.9 * axis)

    def test_staged_construction(self):
        """Una viga pretensada y su prolongación, en kN y m."""
        s = engine.Structure(2, units="kN-m")
        s.material("c", E=32e6)
        s.section("v", A=0.24, I=0.0072)
        for id, x in ((1, 0.0), (2, 10.0), (3, 18.0)):
            s.node(id, (x, 0.0))
        s.member(1, (1, 2), "v", "c")
        s.member(2, (2, 3), "v", "c")
        s.support(1, ("Ux", "Uy"))
        s.support(2, ("Uy",))
        s.support(3, ("Uy",))
        s.uniform_load("q", 1, (0.0, -12.0))
        s.allow_experimental()
        results = s.staged_construction(
            [{"id": "first", "time": 7.0, "age": 7.0, "add": [1, 2], "tendons": ["t"],
              "add_supports": ["s3"], "loads": [{"case": "q"}]},
             {"id": "late", "time": 5000.0}],
            materials=[{"id": "c", "parts": [1, 2], "ageing_coefficient": 0.8,
                        "creep": {"terms": [{"factor": 2.0, "delay": 300.0}]}}],
            tendons=[{"id": "t", "members": [1], "pieces": [
                {"to": 10.0, "offset": [0.0, 0.0], "middle": [-0.2, 0.0]}],
                "area": 8e-4, "modulus": 195e6, "force": 900.0, "chords": 32}],
            combinations=[{"id": "P", "stage": "first", "factor": 0.0, "primary": False}],
            member_parts=4)
        self.close(results.staged.tendon_forces("first", "t")[0], 900.0)
        self.assertLess(results.staged.tendon_forces("late", "t")[3], 900.0)
        self.close(results.staged.load("late")[1], -120.0)
        # Momento secundario por tres momentos: P e L1 / (L1 + L2).
        _, second = results.combination("P").member(1).stations[-1]
        self.close(second[5], 900.0 * 0.2 * 10.0 / 18.0, 2e-3)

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

    def test_each_case_moves_its_supports(self):
        s = engine.Structure(dim=2, units="kN-m")
        for id, x in ((1, 0), (2, 3), (3, 6)):
            s.node(id, (x, 0))
        s.material("steel", E="200 GPa")
        s.section("beam", A=0.01, I=8e-5)
        s.member(1, (1, 2), "beam", "steel")
        s.member(2, (2, 3), "beam", "steel")
        s.fixed(1, 3)
        s.settlement(3, "Uy", "-12 mm", case="sinks")
        s.combination("half", {"sinks": 0.5})
        self.assertEqual(s.model({"method": "linearStatic"}).to_dict()["cases"][0]["prescribed"],
                         [{"node": 3, "dof": "Uy", "value": -0.012}])
        results = s.static_linear()
        shear = 12 * 200e6 * 8e-5 * 0.012 / 6 ** 3
        self.assertAlmostEqual(results.case("sinks").node(1).reactions[1], shear)
        self.assertAlmostEqual(results.combination("half").node(1).reactions[1], shear / 2)

    def test_a_slab_has_the_moment_of_its_support(self):
        s = engine.Structure(units="kN-m")
        for i in range(3):
            s.node(1 + i, (i, 0, 0))
            s.node(11 + i, (i, 1, 0))
        s.material("c", E="30 GPa", G="15 GPa")
        for i in (1, 2):
            s.shell(i, (i, i + 1, i + 11, i + 10), 0.2, "c")
        s.fixed(1)
        s.fixed(11)
        s.edge_moments((1, 2))
        for node in (3, 13):
            s.node_load("tip", node, fz=-5)
        points = s.static_linear().case("tip").shell(1).points
        self.assertAlmostEqual(abs(points[1][3]), 20, places=4)

    def test_a_record_gives_its_spectrum(self):
        from mamut_engine import record_spectrum
        found = record_spectrum.run(
            records=[{"id": "step", "time_step": 0.01, "accelerations": [1.5] * 201}],
            damping=[0.0], periods=[0.0, 0.5]).record_spectra
        self.assertEqual([(s.record, s.damping) for s in found], [("step", 0.0)])
        rigid, half = found[0].points
        self.assertAlmostEqual(rigid.acceleration, 1.5)
        self.assertAlmostEqual(half.pseudo_acceleration, 3.0, places=4)

    def test_a_footing_sinks_lifts_and_is_pushed_along_an_angle(self):
        s = engine.Structure(units="kN-m")
        s.node(1, (0, 0, 0))
        s.support(1, ("Uz",))
        s.limited_spring(1, (1,), "Ux", stiffness=1000, positive=20)
        s.limited_spring(2, (1,), "Uy", stiffness=1000, positive=30, negative=30)
        s.node_load("P", 1, fx=1, fy=1)
        s.allow_experimental()
        found = s.pushover("P", (1, math.pi / 4), [0.1], step=0.01, second_order=False)
        self.assertAlmostEqual(found.pushover.steps[-1].load_factor, 20, places=5)
        self.assertAlmostEqual(found.pushover.steps[-1].displacement, 0.1)
        self.assertAlmostEqual(found.case("final").node(1).displacements[1], 0.02, places=6)

    def test_soil_tests_say_what_is_measured_and_what_estimated(self):
        from mamut_engine import soil_tests
        found = soil_tests.run(
            units="kN-m",
            samples=[{"id": "S1", "water_content": 0.24, "specific_gravity": 2.7,
                      "unit_weight": 19.2, "assumed": ["specific_gravity"]}],
            blow_counts=[{"id": "N1", "blows": 15, "energy_ratio": 0.6, "effective_stress": 100,
                          "overburden": "liao_whitman",
                          "correlations": ["hatanaka_uchida"]}]).soil_tests
        sample, blows = found
        self.assertAlmostEqual(sample.value("dry_unit_weight"), 19.2 / 1.24)
        self.assertEqual([v.origin for v in sample.values[:3]],
                         ["measured", "assumed", "calculated"])
        angle = blows.estimate("hatanaka_uchida")
        self.assertAlmostEqual(math.degrees(angle.value), 231 ** 0.5 + 20)
        self.assertEqual((angle.origin, angle.in_range), ("estimated", True))

    def test_ground_improvement_holds_the_load_of_its_cell(self):
        from mamut_engine import ground_improvement
        found = ground_improvement.run(
            units="kN-m",
            rigid_inclusions=[{
                "id": "RI", "diameter": 0.4, "layout": "square", "spacing": 2.0, "length": 8,
                "young_modulus": 1e7, "toe_resistance": 3000, "installation": "bored",
                "platform": {"thickness": 0.5, "modulus": 60e3, "pressuremeter_modulus": 20e3,
                             "unit_weight": 20, "friction_angle": math.radians(38)},
                "layers": [{"thickness": 8, "modulus": 3000, "pressuremeter_modulus": 2500,
                            "shaft_friction": 25, "ground": "fine"}],
                "load": 60, "top": "slab"}]).rigid_inclusions[0]
        head = next(s for s in found.stations if s.depth == 0)
        area = math.pi * 0.04
        self.assertAlmostEqual(head.force + head.stress * (4 - area), 280)
        self.assertAlmostEqual(found.efficacy, head.force / 280)
        self.assertLess(found.settlement, found.untreated)

    def test_the_ground_of_a_footing_goes_in_the_model(self):
        from mamut_engine import soil_structure
        ground = {"width_x": 3, "width_y": 2, "shear_modulus": 40e3, "poisson": 0.3, "density": 1.8}
        footing, = soil_structure.run(
            units="kN-m", foundations=[{
                "id": "F", **ground, "soil_damping": 0.03, "frequencies": [2.5],
                "structures": [{"id": "S", "direction": "x", "mass": 60, "height": 6,
                                "period": 0.3, "damping": 0.05}]}]).soil_structure
        spring = footing.impedances[0].springs["Ux"]
        self.assertAlmostEqual(spring.dashpot, 2 * spring.stiffness * (spring.radiation + 0.03)
                               / (2 * math.pi * 2.5))
        self.assertGreater(footing.structures[0].lengthening, 1)
        s = engine.Structure(units="kN-m")
        s.node(1, (0, 0, 0))
        s.base_springs(10, (1,), **ground, frequency=2.5)
        s.node_load("push", 1, fx=12)
        moved = s.static_linear().case("push").node(1).displacements[0]
        self.assertAlmostEqual(moved * spring.stiffness, 12)

    def test_a_rigid_link_carries_the_moment_of_its_arm(self):
        s = engine.Structure(units="kN-m")
        for id, xyz in ((1, (0, 0, 0)), (2, (0, 0, 3)), (3, (0.5, 0, 3.5))):
            s.node(id, xyz)
        s.material("steel", E="200 GPa", G="77 GPa")
        s.section("post", A=0.01, J=1e-5, Iy=5e-5, Iz=5e-5)
        s.member(1, (1, 2), "post", "steel")
        s.fixed(1)
        s.rigid_link(2, (3,), dofs=("Ux", "Uy", "Uz"))
        s.node_load("load", 3, fz=-10)
        base = s.static_linear().case("load").node(1).reactions
        self.assertAlmostEqual(base[2], 10)
        self.assertAlmostEqual(base[4], -5)

    def test_other_units_give_the_same_model_and_convert_the_results(self):
        s, si = building_in_millimeters(), building()
        static = {"method": "linearStatic"}
        self.assertEqual(s.model(static).input_sha256, si.model(static).input_sha256)
        results, expected = s.static_linear(), si.static_linear()
        self.assertEqual((results.units, expected.units), ("N-mm", "SI"))
        self.assertEqual(results.to_json(), expected.to_json())
        case, reference = results.combination("U"), expected.combination("U")
        end = (1, 1, 1, 1e3, 1e3, 1e3)
        for member, factors in ((5, end * 2), (7, (1,) * 6), (9, (1e3,))):
            self.close_all(case.member(member).end_forces, reference.member(member).end_forces,
                           factors)
        for a, b in zip(case.nodes, reference.nodes):
            self.close_all(a.displacements, b.displacements, (1e3, 1e3, 1e3, 1, 1, 1))
            self.close_all(a.reactions, b.reactions, end)
            self.assertEqual((a.ux, a.uy, a.uz, a.rx, a.ry, a.rz), a.displacements)
        for a, b in zip(case.member(5).stations, reference.member(5).stations):
            self.assertEqual(a[0], b[0])
            self.close_all(a[1], b[1], end)
        for force, factor in (("Vz", 1), ("My", 1e3)):
            self.close_all(case.member(5).range(force), reference.member(5).range(force),
                           (factor,) * 2)
        for a, b in zip(case.shell(8).points, reference.shell(8).points):
            self.close_all(a, b, (1e-3,) * 3 + (1,) * 3 + (1e-3,) * 2)

    def close_all(self, actual, expected, factors):
        self.assertEqual(len(actual), len(expected))
        self.assertEqual(len(actual), len(factors))
        for a, e, factor in zip(actual, expected, factors):
            self.close(a, e * factor)

    def test_dynamics_and_buckling_in_other_units(self):
        # Voladizo de 4 m, EI = 2000 kN·m², con 0.5 t y 0.02 t·m² en la punta.
        def column(units, meter, newton, kilogram):
            s = engine.Structure(dim=2, units=units)
            s.node(1, (0, 0))
            s.node(2, (0, 4 * meter))
            s.material("m", E=2e10 * newton / meter**2)
            s.section("s", A=meter**2, I=1e-4 * meter**4)
            s.member(1, (1, 2), "s", "m")
            s.fixed(1)
            if kilogram:
                s.mass(2, ux=500 * kilogram, rz=20 * kilogram * meter**2)
            s.node_load("G", 2, fy=-1e3 * newton)
            s.allow_experimental()
            return s
        si = column("SI", 1, 1, 1)
        table = [(0, 3.0), (10, 3.0)]
        for units, meter, newton in (("kN-m", 1, 1e-3), ("N-mm", 1e3, 1),
                                     ("tonf-m", 1, 1 / 9806.65),
                                     ("kip-in", 1 / 0.0254, 1 / 4448.2216152605)):
            kilogram = newton / meter  # 1 N = 1 kg·m/s²
            s = column(units, meter, newton, kilogram)
            for mode, reference in zip(s.modal(2).modes, si.modal(2).modes):
                self.close(mode.period, reference.period)
                tip = mode.shape[-1]
                self.close(500 * kilogram * tip.ux**2
                           + 20 * kilogram * meter**2 * tip.rz**2, 1.0)
                self.close(tip.rz / tip.ux * meter,
                           reference.shape[-1].rz / reference.shape[-1].ux)
                share, whole = mode.participation[0], reference.participation[0]
                self.close(share["effective_mass"], whole["effective_mass"] * kilogram)
                self.close(share["factor"]**2, share["effective_mass"])
            last = s.response_spectrum(2, [((1, 0), [(t, a * meter) for t, a in table])],
                                       damping=0.05).envelopes[-1]
            whole = si.response_spectrum(2, [((1, 0), table)], damping=0.05).envelopes[-1]
            self.close(last.base_shear, whole.base_shear * newton)
            with warnings.catch_warnings():
                warnings.simplefilter("error")  # El atajo ya convierte.
                roots = s.response_spectrum(2, [((1, 0), [(t, a * meter) for t, a in table])],
                                            damping=0.05, modal="srss").envelopes[-1]
            self.assertNotEqual(roots.base_shear, last.base_shear)
            self.close(last.nodes[-1].ux, whole.nodes[-1].ux * meter)
            shaken, whole = (
                x.time_history(1, [((1, 0), [0, 3 * m, -2 * m])], time_step=0.05, damping=0.05,
                               static_loads=[("G", 1.5)], nodes=[2], members=[1])
                for x, m in ((s, meter), (si, 1)))
            self.close(shaken.time_history.base_shear[2][0],
                       whole.time_history.base_shear[2][0] * newton)
            for name in ("displacements", "accelerations"):
                a, b = (getattr(r.time_history.node(2), name)[2] for r in (shaken, whole))
                self.close(a[0], b[0] * meter)
                self.close(a[5], b[5])
            a, b = (r.time_history.member(1).end_forces[2] for r in (shaken, whole))
            for value, reference, unit in zip(a, b, (newton, newton, newton * meter) * 2):
                self.close(value, reference * unit)
            self.close(shaken.case("minimum").node(2).ux, whole.case("minimum").node(2).ux * meter)
            mode, whole = s.buckling("G", 1).buckling_modes[0], si.buckling("G", 1).buckling_modes[0]
            self.close(mode.factor, whole.factor)
            self.close(mode.shape[-1].ux, whole.shape[-1].ux)
            self.close(mode.shape[-1].rz * meter, whole.shape[-1].rz)
            by_case = column(units, meter, newton, 0)
            by_case.mass_from_case("G", gravity=9.81 * meter)
            self.close(by_case.modal(1).modes[0].participation[0]["total_mass"],
                       1e3 / 9.81 * kilogram)

    def test_self_weight_is_the_load_and_the_mass_of_the_structure(self):
        for units, length, gravity in (("SI", 1, 9.8), ("N-mm", 1e-3, "9.8 m/s2")):
            s = engine.Structure(dim=3, units=units)
            for id, xyz in enumerate(((0, 0, 0), (4, 0, 0), (4, 3, 0), (0, 3, 0)), 1):
                s.node(id, tuple(x / length for x in xyz))
                s.fixed(id) if id < 3 else None
            s.material("c", E="30 GPa", G="12.5 GPa", rho="2500 kg/m3")
            s.section("b", A="0.1 m2", J="1e-3 m4", Iy="1e-3 m4", Iz="1e-3 m4")
            s.shell(1, (1, 2, 3, 4), 0.2 / length, "c")
            s.member(2, (3, 4), "b", "c")
            s.self_weight("D", gravity=gravity)
            s.surface_load("L", 1, (0, 0, "-2 kPa"))
            s.mass_from_cases({"D": 1, "L": 0.25}, gravity=gravity)
            case = s.static_linear().case("D")
            mass = 2500 * (4 * 3 * 0.2 + 4 * 0.1)
            self.close(sum(case.node(n).reactions[2] for n in (1, 2)), mass * 9.8)
            total = s.modal(1).modes[0].participation[0]["total_mass"]
            tonnes = 1 if units == "SI" else 1e-3
            self.close(total, (mass + 0.25 * 2000 * 12 / 9.8) * tonnes)

    def test_a_seismic_load_and_the_spectrum_raised_to_it(self):
        for units, length, force in (("SI", 1, 1), ("kip-in", 0.0254, 4448.2216152605)):
            s = engine.Structure(dim=2, units=units)
            s.material("m", E="20 GPa")
            s.section("s", A="0.1 m2", I="1e-3 m4")
            for i in range(3):
                s.node(i, (0, f"{3 * i} m"))
            s.fixed(0)
            for i in (1, 2):
                s.support(i, ("Uy", "Rz"))
                s.member(i, (i - 1, i), "s", "m")
                s.node_load("D", i, fy="-10 kN")
                s.story(f"P{i}", f"{3 * i - 3} m", f"{3 * i} m")
            s.seismic_load("E", (1, 0), weight={"D": 1.0}, coefficient=0.3, exponent=1)
            r = s.static_linear()
            load = r.seismic_load("E")
            self.close(load.weight * force, 20e3)
            self.close(load.base_shear * force, 6e3)
            self.close(load.stories[1].force * force, 4e3)
            self.assertEqual((load.stories[1].torsion, load.stories[1].center), (0, None))
            lateral = r.case("E").story("P1").lateral
            self.close(lateral.stiffness * force / length, 12 * 2e10 * 1e-3 / 27)
            self.close(lateral.ratio_above, 1)
            self.assertIsNone(r.case("D").story("P1").lateral)
            with self.assertRaises(KeyError):
                r.seismic_load("D")
            s.mass_from_case("D", gravity="9.81 m/s2")
            table = [(0, "0.1 m/s2"), (9, "0.1 m/s2")]
            envelopes = s.response_spectrum(2, [((1, 0), table)], damping=0.05,
                                            minimum_shear=[load.base_shear]).envelopes
            self.close(envelopes[0].base_shear, load.base_shear)
            self.assertGreater(envelopes[0].scale, 1)
            self.assertIsNone(envelopes[1].scale)
            self.assertEqual(envelopes[0].accidental_torsion, [])
        with self.assertRaises(ValueError):
            s.seismic_load("E", (1, 0), weight={"D": 1.0}, exponent=1)

    def test_gravity_with_the_spectrum_in_both_senses(self):
        for units, length, force in (("SI", 1, 1), ("kN-m", 1, 1e3), ("N-mm", 1e-3, 1)):
            s = engine.Structure(dim=2, units=units)
            s.material("m", E="20 GPa")
            s.section("s", A="0.1 m2", I="1e-3 m4")
            s.node(1, (0, 0))
            s.node(2, (0, "3 m"))
            s.fixed(1)
            s.member(1, (1, 2), "s", "m")
            s.story("P", 0, "3 m")
            s.group("wall", members=[1])
            s.node_load("D", 2, fy="-50 kN")
            s.node_load("W", 2, fx="4 kN")
            s.mass_from_case("D", gravity="10 m/s2")
            table = [(0, "2 m/s2"), (9, "2 m/s2")]
            r = s.response_spectrum(1, [((1, 0), table)], damping=0.05, combinations=[
                ("D+E", ["D"], 1.0), ("D+W+E", [("D", 1.2), ("W", 0.5)], 1.5)])
            self.assertEqual([c.id for c in r.seismic_combinations], ["D+E", "D+W+E"])
            s.combination("U", {"D": 1.4, "W": 1.0})
            both = s.response_spectrum(1, [((1, 0), table)], damping=0.05, with_loads=True,
                                       combinations=[("D+E", ["D"], 1.0)])
            self.assertEqual([c.id for c in both.seismic_combinations], ["D+E"])
            self.close(both.combination("U").node(1).reactions[1] * force, 70e3)
            found = r.seismic_combination("D+W+E")
            self.assertEqual(found.spectrum_factor, 1.5)
            # A force toward +X turns the base about -Z.
            for case, base, shear, turn in (
                    (found.maximum, found.base_force[0], 17e3, 13e3 * 3),
                    (found.minimum, found.base_force[1], -13e3, -17e3 * 3)):
                self.close(base[0] * force, shear)
                self.close(base[1] * force, -60e3)
                story = case.story("P")
                self.close(story.bottom[0] * force, shear)
                for cut in (story.concurrent, story.group("wall").concurrent):
                    self.close(cut.bottom[2][0] * force, -60e3)
                    self.close(cut.bottom[2][2] * force * length, turn)
                rows = case.member(1).concurrent[0]
                self.close(rows[2][0] * force, -60e3)
                self.close(rows[2][2], case.member(1).stations[0][1][5])
            self.assertIsNotNone(r.envelopes[0].story("P").concurrent)
            with self.assertRaises(KeyError):
                r.seismic_combination("D")
        self.assertIsNone(s.static_linear().case("D").story("P").concurrent)

    def test_accidental_torsion_with_its_amplification_in_any_units(self):
        expected = []
        for units, length, force in (("SI", 1, 1), ("kN-m", 1, 1e3), ("N-mm", 1e-3, 1)):
            s = engine.Structure(dim=3, units=units)
            s.material("c", E="25 GPa", G="10 GPa")
            for name, inertia in (("a", "1e-3 m4"), ("b", "4e-3 m4")):
                s.section(name, A="0.16 m2", J="1e-3 m4", Iy=inertia, Iz=inertia)
            for k, (x, y) in enumerate(((0, 0), (6, 0), (6, 4), (0, 4))):
                s.node(k, (f"{x} m", f"{y} m", 0))
                s.node(10 + k, (f"{x} m", f"{y} m", "3 m"))
                s.fixed(k)
                s.member(k, (k, 10 + k), "a" if y else "b", "c")
                s.node_load("D", 10 + k, fz="-100 kN")
            s.diaphragm(10, (11, 12, 13))
            s.story("P1", 0, "3 m")
            s.seismic_load("E", (1, 0), weight={"D": 1.0}, coefficient=0.1, exponent=1,
                           eccentricity=0.05, amplification=(1.1, 3))
            floor = s.static_linear().seismic_load("E").stories[0]
            self.assertGreater(floor.amplification, 1)
            self.close(floor.torsion * force * length, 40e3 * 0.05 * 4 * floor.amplification)
            s.mass_from_case("D", gravity="10 m/s2")
            table = [(0, "2 m/s2"), (9, "2 m/s2")]
            r = s.response_spectrum(3, [((1, 0), table), ((0, 1), table)], damping=0.05,
                                    eccentricity=0.05, amplification=(1.1, 3))
            self.assertEqual(r.envelopes[2].accidental_torsion, [])
            t = r.envelopes[0].accidental_torsion[0]
            self.close(t.torsion, t.force * 0.05 * 4 / length * t.amplification)
            expected.append((t.id, t.force * force, t.amplification,
                             r.envelopes[2].member(0).range("My")[1] * force * length))
        for other in expected[1:]:
            self.assertEqual(other[0], "P1")
            for a, b in zip(other[1:], expected[0][1:]):
                self.close(a, b)

    def test_area_and_pressure_loads_reach_the_supports_in_any_units(self):
        for units, length in (("SI", 1), ("N-mm", 1e-3)):
            s = engine.Structure(dim=3, units=units)
            s.material("c", E="30 GPa", G="12.5 GPa")
            s.section("b", A="0.1 m2", J="1e-3 m4", Iy="1e-3 m4", Iz="1e-3 m4")
            for k, (x, y) in enumerate(((0, 0), (4, 0), (4, 3), (0, 3)), 1):
                s.node(k, (x / length, y / length, 0))
                s.node(k + 4, (x / length, y / length, 2 / length))
                s.fixed(k)
            s.member(1, (1, 5), "b", "c")
            s.member(2, (2, 6), "b", "c")
            s.member(3, (5, 6), "b", "c")
            s.member(4, (6, 7), "b", "c")
            s.member(5, (8, 5), "b", "c")
            s.shell(6, (3, 4, 8, 7), "0.2 m", "c")   # +z local es +Y
            s.area_load("two", (5, 6, 7, 8), (0, 0, "-2 kPa"))
            s.area_load("one", (5, 6, 7, 8), (0, 0, "-2 kPa"), span=(0, 1, 0))
            s.pressure_load("water", [6], level="1.5 m", unit_weight="10 kN/m3")
            r = s.static_linear()
            def total(case, axis):
                return sum(r.case(case).node(n).reactions[axis] for n in (1, 2, 3, 4))
            self.close(total("two", 2), 24e3)
            self.close(total("one", 2), 24e3)
            self.close(total("water", 1), -10e3 * 1.5 ** 2 / 2 * 4)
            s.area_load("bad", (5, 6, 7), (0, 0, -1), span=(1, 0, 0))
            with self.assertRaisesRegex(engine.EngineError, "7-5"):
                s.static_linear()

    def test_stories_share_the_forces_and_read_in_other_units(self):
        read = []
        for units, length in (("SI", 1), ("N-mm", 1e-3)):
            s = engine.Structure(dim=3, units=units)
            s.material("c", E="30 GPa", G="12.5 GPa", rho="2500 kg/m3")
            s.section("b", A="0.1 m2", J="1e-3 m4", Iy="1e-3 m4", Iz="1e-3 m4")
            plan = ((0, 0), (4, 0), (4, 3), (0, 3))
            for k, (x, y) in enumerate(plan, 1):
                s.node(k, (x / length, y / length, 0))
                s.node(k + 4, (x / length, y / length, 3 / length))
                s.fixed(k)
            s.member(1, (1, 5), "b", "c")
            s.member(2, (2, 6), "b", "c")
            s.shell(3, (3, 4, 8, 7), "0.2 m", "c")
            s.diaphragm(5, (6, 7, 8))
            s.story("P1", 0, 3 / length)
            s.group("wall", shells=[3])
            s.group("columns", members=[1, 2])
            s.mass(6, ux="2 t", uy="2 t")
            s.node_load("H", 5, fx="50 kN", fy="-20 kN")
            r = s.static_linear()
            story = r.case("H").story("P1")
            self.close(story.bottom[0], 5e4)
            self.close(story.bottom[1], -2e4)
            parts = [story.group(id).bottom[0] for id in ("wall", "columns")]
            self.close(sum(parts), 5e4)
            self.assertGreater(parts[0], parts[1])
            tops = [r.case("H").node(k).displacements[0] for k in (5, 6, 7, 8)]
            drift = story.drift_x
            assert drift is not None
            self.close(drift.peak.value, max(tops) * length / 3)
            data = r.story("P1")
            self.close(data.top, 3 / length)
            self.close(data.mass[0], 2000 if units == "SI" else 2)
            assert data.center_of_mass is not None and data.center_of_rigidity is not None
            self.close(data.center_of_mass[0], 4 / length)
            wall = data.group("wall").bottom_point
            assert wall is not None
            self.close(wall[0], 2 / length)
            read.append((data.center_of_rigidity[1] * length, story.bottom[5] * length))
            for call in (lambda: r.story("P9"), lambda: story.group("x"),
                         lambda: r.case("H").story("P9")):
                self.assertRaises(KeyError, call)
        for si, other in zip(*read):
            self.close(other, si)

    def test_wrong_units_are_errors(self):
        s = engine.Structure(units="kN-m")
        for call, part in (
                (lambda: s.material("m", E="200 kN"), "stress"),
                (lambda: s.material("m", E="2.1e6 kg/cm2"), "kgf"),
                (lambda: s.material("m", E="200e9 Pa", rho="24 kN/m3"), "weight"),
                (lambda: s.node(1, ("4", 0)), "no unit"),
                (lambda: s.settlement(1, "Rx", "1 mm"), "rad"),
                (lambda: s.spring(1, (1,), "Ux", "5 kN*m/rad"), "kN/m"),
                (lambda: s.temperature_load("Q", 1, "1e-5 K", 10), "1/K"),
                (lambda: engine.Structure(units="kN-mm"), "tonf-m")):
            with self.assertRaises(engine.InvalidInputError) as caught:
                call()
            self.assertIn(part, str(caught.exception))

    def test_likely_unit_mistakes_warn(self):
        def beam(E=200e9, L=4.0, I=8e-5, rho=7850, P=12e3):
            s = engine.Structure(dim=2)
            s.node(1, (0, 0))
            s.node(2, (L, 0))
            s.material("steel", E=E, rho=rho)
            s.section("beam", A=0.01, I=I)
            s.member(1, (1, 2), "beam", "steel")
            s.fixed(1)
            s.node_load("Q", 2, fy=-P)
            return s
        scale, large = "API-W-INPUT-SCALE", "API-W-LARGE-DISPLACEMENT"
        for wrong, codes in (({}, []), ({"E": 200e6, "P": 12}, [scale]),
                             ({"E": 200e3}, [scale, large]), ({"E": 200}, [large]),
                             ({"I": 8000}, [scale]),
                             ({"L": 4000}, [large]), ({"rho": 78500}, [scale])):
            with self.subTest(wrong), warnings.catch_warnings(record=True) as caught:
                warnings.simplefilter("always")
                results = beam(**wrong).static_linear()
                self.assertEqual([d["code"] for d in results.diagnostics], codes)
                self.assertEqual(results.status, "warning" if codes else "ok")
                self.assertEqual([w.category for w in caught], [engine.UnitsWarning] * len(codes))
                self.assertTrue(all(w.filename == __file__ for w in caught))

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

    def test_a_column_of_one_member_buckles_between_fixed_ends(self):
        critical = 4 * math.pi**2 * 2e10 * 1e-4 / 16
        for units, meter in (("SI", 1.0), ("N-mm", 1e3)):
            s = engine.Structure(dim=2, units=units)
            s.allow_experimental()
            s.material("m", E="20 GPa")
            s.section("s", A="1 m^2", I="1e-4 m^4")
            s.node(1, (0, 0))
            s.node(2, (0, 4 * meter))
            s.member(1, (1, 2), "s", "m")
            s.fixed(1)
            s.support(2, ("Ux", "Rz"))
            s.node_load("G", 2, fy=-critical)
            mode, = s.buckling("G", 1).buckling_modes
            self.close(mode.factor, 1.0, 8e-3)
            column, = mode.members
            self.assertEqual((column.id, [p.position for p in column.points]), (1, [0.25, 0.5, 0.75]))
            quarter, middle, _ = (p.displacements for p in column.points)
            self.close(quarter[0] / middle[0], 0.5, 1e-2)
            # v = 1 - cos(2 pi x/L): the largest slope over the largest sway is pi/L.
            self.close(abs(quarter[5] / middle[0]), math.pi / (4 * meter), 2e-2)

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
        s.combination("U", {"G": 0.3, "H": 1.0})
        self.close(s.p_delta_combinations().combination("U").node(parts + 1).ux, tip, 1e-4)
        self.close(s.buckling("G", 1).buckling_modes[0].factor, 1.0, 1e-4)
        self.assertEqual(s.buckling("G", 1, member_parts=1).buckling_modes[0].members, [])
        s.mass(parts + 1, ux=mass)
        k = 3 * stiffness / length**3
        mode, = s.modal(1).modes
        self.close(mode.period, 2 * math.pi * math.sqrt(mass / k))
        spectrum = s.response_spectrum(1, [((1, 0), [(0, 3.0), (10, 3.0)])], damping=0.05)
        self.close(spectrum.envelopes[-1].base_shear, 3.0 * mass)
        self.close(spectrum.envelopes[-1].nodes[-1].ux, 3.0 * mass / k)
        self.close(spectrum.envelopes[-1].base_force[0], 3.0 * mass)
        self.assertIsNone(spectrum.envelopes[0].residual)
        # Un modo tiene toda la masa: fuera de él no queda nada.
        whole = s.response_spectrum(1, [((1, 0), [(0, 3.0), (10, 3.0)])], damping=0.05,
                                    residual=[2.0]).envelopes[0].residual
        assert whole is not None
        self.assertAlmostEqual(whole[0], 0.0, delta=1e-9 * mass)
        self.assertAlmostEqual(whole[1][parts + 1].ux, 0.0, delta=1e-9 * mass / k)

        # Aceleración constante sin amortiguamiento: u = -a/w² (1 - cos wt).
        shaken = s.time_history(1, [((1, 0), [3.0] * 50)], time_step=0.01, damping=0.0,
                                static_loads=["G"], nodes=[parts + 1], members=[1, 2])
        history = shaken.time_history
        expected = [-3.0 * mass / k * (1 - math.cos(math.sqrt(k / mass) * 0.01 * i))
                    for i in range(50)]
        for row, u in zip(history.node(parts + 1).displacements, expected):
            self.assertAlmostEqual(row[0], u, delta=1e-9 * mass / k)
        found = history.node(parts + 1).parts
        self.close(found["modes"][0][0][0], 1.0)
        self.assertAlmostEqual(found["rest"][0][0], 0.0, delta=1e-9 * mass / k)
        self.assertEqual(found["constant"][1], history.node(parts + 1).displacements[0][1])
        self.assertRaises(KeyError, history.node, 1)
        self.assertRaises(KeyError, history.member, 3)
        peak, = history.peaks
        step = round(peak["time"] / 0.01)
        self.assertEqual(peak["case"], "peak1")
        self.assertEqual(shaken.case("peak1").member(1).end_forces,
                         history.member(1).end_forces[step])
        self.assertIsNone(spectrum.time_history)
        block = shaken.to_arrays().blocks[-1]
        self.assertEqual(block.path, ("time_history",))
        self.assertEqual(block.matrices["displacements"].shape, (50, 6))
        self.assertEqual(block.matrices["base_shear"].shape, (50, 3))
        forces = block.matrices["end_forces_local/frame2d.euler_elastic"]
        self.assertEqual(forces.shape, (100, 6))
        self.assertEqual((forces.row_ids[50], forces.row_indices[50 + step]), (2, step))
        self.assertEqual(tuple(forces.values[step]), history.member(1).end_forces[step])

    def test_round_steel_column_yields_along_any_direction(self):
        # Círculo del todo plástico: M = 4/3 fy R³, sin axil.
        s = engine.Structure(units="kN-m")
        s.steel("m", E="200 GPa", fy="250 MPa", b=0)
        s.fiber_section("s", circles=[("m", (0, 0), 0.1, 10, 36)], torsion=1e4)
        s.node(0, (0, 0, 0))
        s.fixed(0)
        s.node(1, (0, 0, 3))
        s.fiber_member(1, (0, 1), "s")
        s.node_load("H", 1, fx=0.6, fy=0.8)
        s.allow_experimental()
        r = s.pushover("H", (1, "Uy"), [0.2], step=0.02, second_order=False)
        section = r.case("final").member(1).sections[0]
        self.assertAlmostEqual(math.hypot(section.moment, section.moment_y) / (1000 / 3), 1,
                               delta=0.02)
        table = r.to_arrays().blocks[0].matrices["fiber_sections"]
        self.assertEqual(table.shape, (7, 7))

    def test_hinge_turns_at_its_capacity(self):
        # Voladizo con una rótula en la base: H L = capacidad con 100 kN de compresión.
        s = engine.Structure(units="kN-m")
        s.material("m", E="200 GPa", G="77 GPa")
        s.section("s", A=0.01, J=1e-4, Iy=4e-4, Iz=8e-4)
        s.hinge("h", [(-1000, (50, 50), (90, 90)), (0, (100, 100), (180, 180))], exponent=2,
                curve_y=[(0, 1)], curve_z=[(0, 1)], repeated=0)
        s.node(0, (0, 0, 0))
        s.fixed(0)
        s.node(1, (0, 0, 3))
        s.member(1, (0, 1), "s", "m", hinge_i="h")
        s.node_load("P", 1, fz=-100)
        s.node_load("H", 1, fx=1)
        s.allow_experimental()
        r = s.pushover("H", (1, "Ux"), [0.1], step=0.02, gravity=["P"], second_order=False)
        self.assertAlmostEqual(r.pushover.steps[-1].lateral_force * 3, 95, delta=1e-3)
        hinge, = r.case("final").member(1).hinges
        self.assertAlmostEqual(hinge.moment[0], -95, delta=1e-3)
        self.assertAlmostEqual(hinge.usage, 1, delta=1e-9)

    def test_reinforced_panel_yields_in_both_directions(self):
        # Panel a cortante con las dos armaduras en fluencia: t = fy √(ax ay).
        s = engine.Structure(units="kN-m")
        s.steel("a", E="200 GPa", fy="420 MPa", b=0.001)
        s.reinforced_section("p", thickness=0.2, strips=1, fc="30 MPa", ec0=0.002, fcu="6 MPa",
                             ecu=0.01, bars=[("a", 1.2e-3, 0, 0), ("a", 5e-4, 0, math.pi / 2)])
        for i, (x, z) in enumerate([(0, 0), (1, 0), (1, 1), (0, 1)], 1):
            s.node(i, (x, 0, z))
        s.section_shell(1, (1, 2, 3, 4), "p", axis=(1, 0, 0))
        s.support(1, ("Ux", "Uy", "Uz", "Rx", "Rz"))
        s.support(2, ("Uy", "Uz", "Rx", "Rz"))
        s.support(3, ("Uy", "Rx", "Rz"))
        s.support(4, ("Uy", "Rx", "Rz"))
        for i, x, z in [(1, -1, -1), (2, -1, 1), (3, 1, 1), (4, 1, -1)]:
            s.node_load("H", i, fx=x / 2, fz=z / 2)
        s.allow_experimental()
        r = s.pushover("H", (3, "Ux"), [0.012], step=0.0005, second_order=False)
        self.assertAlmostEqual(r.pushover.steps[-1].load_factor / (420e3 * math.sqrt(6e-7)), 1,
                               delta=0.01)
        strains = r.case("final").shell(1).strains
        self.assertEqual([name for name, _, _ in strains], ["concrete", "a", "a"])

    def test_performance_point_by_n2(self):
        # Voladizo elastoplástico: Fy = 90/3 kN, k = 3EI/h³; periodo mayor que el de esquina.
        s = engine.Structure(units="kN-m")
        s.material("m", E="200 GPa", G="77 GPa")
        s.section("s", A=0.01, J=1e-5, Iy=1e-4, Iz=1e-4)
        s.hinge("h", [(0, (90, 90), (90, 90))], exponent=2, curve_y=[(0, 1)], curve_z=[(0, 1)],
                repeated=0)
        s.node(0, (0, 0, 0))
        s.fixed(0)
        s.node(1, (0, 0, 3))
        s.member(1, (0, 1), "s", "m", hinge_i="h")
        s.mass(1, ux=20, uy=20)
        s.allow_experimental()
        fluencia = 30 / (3 * 2e4 / 27)
        sismo = engine.PushoverDemand((1, 0, 0), [(0, 6), (3, 6)], damping=0.05, corner_period=0.4)
        r = s.pushover({"kind": "uniform", "direction": [1, 0, 0]}, (1, "Ux"), [10 * fluencia],
                       step=fluencia, second_order=False, performance=sismo)
        punto = r.pushover.performance
        self.assertAlmostEqual(punto.ductility, 20 * 6 / 30, delta=1e-4)
        self.assertAlmostEqual(punto.mass, 20, delta=1e-6)
        self.assertAlmostEqual(r.case("performance").node(1).displacements[0], 4 * fluencia,
                               delta=1e-5)
        self.assertAlmostEqual(r.pushover.unit_force[0], 1e-3, delta=1e-12)

    def test_pushover_balances_the_overturning_and_reads_in_other_units(self):
        # Voladizo de acero totalmente plástico: H L + P d = fy b h²/4 - P²/(4 b fy).
        side, height, fy, axial, sway = 0.1, 3.0, 250e6, 2e5, 0.2
        curves = []
        for units, meter, newton in (("SI", 1, 1), ("N-mm", 1000, 1), ("kN-m", 1, 1e-3)):
            s = engine.Structure(dim=2, units=units)
            half = side / 2 * meter
            s.steel("m", E="200 GPa", fy=fy * newton / meter**2, b=0)
            s.fiber_section("s", patches=[("m", (-half, half), (-half, half), 40)],
                            crushing_length="20 cm")
            zone = s._document({})["model"]["sections"][0]["fibers"]["crushing_length"]
            self.close(zone, 0.2)
            s.node(0, (0, 0))
            s.fixed(0)
            for i in range(1, 9):
                s.node(i, (0, height * meter * i / 8))
                s.fiber_member(i, (i - 1, i), "s")
            s.node_load("P", 8, fy=-axial * newton)
            s.node_load("H", 8, fx=1000 * newton)
            s.allow_experimental()
            r = s.pushover("H", (8, "Ux"), [sway * meter], step="1 cm", gravity=["P"])
            last = r.pushover.steps[-1]
            self.assertIsNone(r.pushover.stopped)
            self.close(last.displacement, sway * meter)
            plastic = fy * side**3 / 4 - axial**2 / (4 * side * fy)
            base = last.lateral_force / newton * height + axial * sway
            self.assertAlmostEqual(base / plastic, 1, delta=0.02)
            section = r.case("final").member(1).sections[0]
            least, greatest = section.strains["m"]
            self.close(abs(section.curvature) * side * meter * 39 / 40, greatest - least)
            self.assertAlmostEqual(section.axial_force / newton / -axial, 1, delta=0.01)
            self.assertAlmostEqual(abs(section.moment) / newton / meter / plastic, 1, delta=0.03)
            curves.append(r)
        block = curves[1].to_arrays().blocks[-1]
        self.assertEqual((block.path, block.matrices["curve"].shape), (("pushover",), (21, 3)))
        table = curves[1].to_arrays().blocks[0].matrices["fiber_sections"]
        self.assertEqual((table.shape, table.row_ids[7], table.row_indices[13]), ((56, 5), 2, 6))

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


class ConcreteDesign(unittest.TestCase):
    """La misma viga en dos sistemas de unidades, contra 1,5 q L²/8 y 1,5 q L/2."""

    close = StructureTest.close

    def results(self, units: Any, load: float, modulus: str) -> engine.Results:
        s = engine.Structure(dim=2, units=units)
        s.node(1, (0, 0))
        s.node(2, (6, 0))
        s.material("c", E=modulus)
        s.section("b", A=0.18, I=5.4e-3)
        s.member(1, (1, 2), "b", "c")
        s.support(1, ("Ux", "Uy"))
        s.support(2, ("Uy",))
        s.uniform_load("dead", 1, (0, -load))
        s.combination("factored", {"dead": 1.5})
        s.allow_experimental()
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        design = json.loads((path / "concrete-design.json").read_text())["concrete_design"]
        design["members"] = [{"members": [1], "section": "beam", "strength": ["factored"],
                              "service": ["dead"]}]
        s.concrete_design(design)
        buckling = {"method": "buckling.linear", "options": {
            "mode_count": 1, "reference": {"case": "dead", "factor": 1.0}}}
        self.assertNotIn("concrete_design", s.model(buckling).to_dict())
        return s.static_linear()

    def test_member_against_hand_values(self):
        si, kn = (self.results(*case).concrete_members[0]
                  for case in (("SI", 20e3, "26 GPa"), ("kN-m", 20, "26 GPa")))
        self.assertEqual((si.member, si.section, si.range), (1, "beam", None))
        for found, unit in ((si, 1.0), (kn, 1e3)):
            strength, stirrups, struts = found.strength, found.stirrups, found.struts
            crack, steel = found.crack_width, found.steel_stress
            assert strength and stirrups and struts and crack and steel
            self.assertEqual((strength.source, strength.position), ("factored", 0.5))
            assert strength.force and stirrups.shear
            self.assertAlmostEqual(strength.force[2] * unit, 135e3, delta=1e-3)
            self.assertAlmostEqual(abs(stirrups.shear[0]) * unit, 90e3, delta=1e-3)
            self.assertAlmostEqual(strength.value, si.strength.value, delta=1e-9)
            self.assertAlmostEqual(steel.value * unit, si.steel_stress.value, delta=1)
            self.assertAlmostEqual(crack.value, si.crack_width.value, delta=1e-12)
            self.assertGreater(crack.value, 0)
            self.assertEqual(found.unresisted, engine.Unresisted((0, 0), 0))

    def test_chosen_bars_and_deflection(self):
        """Opciones, resistencia sin estribos y flecha de la viga del ejemplo."""
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        document = json.loads((path / "concrete-reinforcement.json").read_text())
        found = engine.run(document)
        beam, (girder, *_) = found.concrete_members[-1], found.concrete_deflections
        chosen, plain = beam.chosen, beam.plain
        assert chosen and plain and beam.crack_width
        self.assertTrue(chosen.enough)
        self.assertLessEqual(beam.crack_width.value, 0.4e-3)
        self.assertAlmostEqual(chosen.bar_area, sum(b.area * b.count for b in chosen.bars))
        self.assertEqual([s.web for s in chosen.stirrups], ["z"])
        assert plain.shear and plain.torsion is not None
        self.assertAlmostEqual(
            plain.value, abs(plain.shear[0]) / 60e3 + abs(plain.torsion) / 4e3)
        self.assertEqual((girder.id, girder.source, girder.length), ("girder", "dead", 6))
        self.assertAlmostEqual(girder.position, 3)
        self.assertLess(girder.deflection[1], 0)
        self.assertGreater(girder.cracked, 0.5)

    def test_capacity_shears_and_joints(self):
        """Rótulas del ejemplo: equilibrio de la viga y del nudo."""
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        found = engine.run(json.loads((path / "concrete-capacity.json").read_text()))
        girder, column = found.concrete_capacity_shears
        self.assertEqual((girder.id, girder.member, girder.section), ("girder", 3, "beam"))
        self.assertAlmostEqual(
            abs(girder.shear), abs(girder.loads) + sum(girder.hinges) / girder.length, delta=1e-3)
        self.assertEqual(girder.utilization, max(girder.stirrups, girder.struts, girder.plain))
        self.assertAlmostEqual(column.loads, 0, delta=1e-3)
        for joint in found.concrete_joints:
            strength, shear = joint.strength, joint.shear
            assert strength and shear
            self.assertEqual(joint.toward, (1, 0, 0))
            self.assertAlmostEqual(strength.ratio, strength.columns / strength.beams)
            self.assertAlmostEqual(shear.shear, shear.chords - shear.columns, delta=1e-6)
            self.assertAlmostEqual(shear.utilization, shear.shear / 9e5)

    def test_strips(self):
        """Viga de acople del ejemplo, hecha con láminas, como banda y en el diseño."""
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        found = engine.run(json.loads((path / "strips.json").read_text()))
        (beam,) = found.concrete_strips
        self.assertEqual((beam.strip, beam.section, beam.range), ("beam", "beam", None))
        assert beam.strength and beam.stirrups and beam.chosen
        self.assertTrue(beam.chosen.enough)
        most = found.seismic_combination("1.2D+E").maximum
        self.assertEqual([p for p, _ in most.strip("beam").stations], [0, 0.5, 0.5, 1])
        self.assertEqual(len(most.strip("beam").concurrent), 4)
        # El muro girado, como grupo con ejes propios y como banda.
        base = most.strip("pier").stations[0][1]
        group = most.story("P1").group("pier").bottom
        for a, b in ((base[0], group[2]), (base[1], group[0]), (base[2], group[1])):
            self.assertAlmostEqual(a, b, delta=1e-3)
        with self.assertRaises(KeyError):
            most.strip("x")

    def test_trusses(self):
        """Muro bajo del ejemplo: tirante del borde por momentos en el pie de la biela."""
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        found = engine.run(json.loads((path / "concrete-trusses.json").read_text()))
        low, drawn = found.concrete_trusses
        self.assertEqual((low.truss, low.strip, low.source), ("low", "wall", "0.9D+E"))
        tie = (400e3 * 3 + 200e3 * 1.5) / 3.6 - 0.9 * 250e3 / 2
        self.assertAlmostEqual(low.bars["edge-l0"][0], tie, delta=1e-3)
        self.assertAlmostEqual(low.bars["edge-l0"][1], tie / 400e3)
        self.assertAlmostEqual(low.utilization, 500 / 650)
        for value, expected in zip(low.force or (), (-225e3, 600e3, -1500e3), strict=True):
            self.assertAlmostEqual(value, expected, delta=1e-3)
        self.assertEqual((low.nodes, low.points, low.chosen), ({}, {}, None))
        assert drawn.chosen and drawn.outside
        self.assertTrue(drawn.chosen.enough and drawn.utilization <= 1)
        # 600 y 800 mm² entre 0.02 y 0.2 m de espesor.
        self.assertEqual(drawn.sizes["node0.1"], (0.2, 0.15))
        self.assertEqual(set(drawn.sizes), set(drawn.points))
        # La gravedad con 1 cm de curvatura inicial.
        self.assertGreater(drawn.outside.moment, 2500)
        self.assertGreater(drawn.outside.utilization or 0, 0)
        self.assertEqual(set(drawn.chosen.areas), {"edge", "floor"})
        self.assertEqual(set(drawn.nodes), set(drawn.points))
        for ends in drawn.bar_nodes.values():
            self.assertLessEqual(set(ends), set(drawn.nodes))
        self.assertLess(drawn.outside.shear, 1e-3)
        (face,) = found.concrete_strips
        self.assertEqual((face.truss, face.section), ("drawn", "face"))

    def test_triangles_beside_a_quad(self):
        """Losa de 2×1 m con un cuadrilátero y dos triángulos: reparte la carga entre sus apoyos."""
        s = engine.Structure()
        s.material("c", E=25e9, G=10e9)
        for i, (x, y) in enumerate([(0, 0), (1, 0), (2, 0), (0, 1), (1, 1), (2, 1)], 1):
            s.node(i, (x, y, 0))
        s.shell(1, (1, 2, 5, 4), 0.2, "c")
        s.shell(2, (2, 3, 6), 0.2, "c")
        s.shell(3, (2, 6, 5), 0.2, "c")
        for corner in (1, 3, 4, 6):
            s.pinned(corner)
        for shell in (1, 2, 3):
            s.surface_load("live", shell, (0, 0, -5e3))
        case = s.static_linear().case("live")
        self.assertEqual([len(case.shell(i).points) for i in (1, 2, 3)], [5, 4, 4])
        self.assertAlmostEqual(sum(n.reactions[2] for n in case.nodes), 10e3, 5)

    def test_slab_on_ground(self):
        """Una carga igual asienta igual; en kN-m, y el ejemplo de losa con cuatro columnas."""
        s = engine.Structure(units="kN-m")
        s.material("c", E=30e6, G=12.5e6)
        for i, (x, y) in enumerate([(0, 0), (2, 0), (2, 1), (0, 1)], 1):
            s.node(i, (x, y, 0))
        s.shell(1, (1, 2, 3, 4), 0.4, "c")
        s.shell_bed("raft", [1], 30e3, friction=5e3)
        s.surface_load("live", 1, (0, 0, -20))
        ground = s.static_linear().case("live").ground("raft")
        self.assertEqual(set(ground.pressures), {1, 2, 3, 4})
        for pressure in (*ground.pressures.values(), ground.max[1], ground.min[1]):
            self.assertAlmostEqual(pressure, 20, 6)
        self.assertAlmostEqual(ground.force[2], 40, 6)
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        found = engine.run(json.loads((path / "shell-raft.json").read_text()))
        dead, wind = (found.case(name).ground("raft") for name in ("dead", "wind"))
        both = found.combination("1.2D+1.6W").ground("raft")
        for node, pressure in both.pressures.items():
            self.assertAlmostEqual(pressure,
                                   1.2 * dead.pressures[node] + 1.6 * wind.pressures[node], 5)
        self.assertLess(dead.min[1], dead.max[1])

    def test_beam_on_ground(self):
        """Una viga con la carga en el centro: el suelo la devuelve entera; y el ejemplo."""
        s = engine.Structure(units="kN-m")
        s.material("c", E=25e6, G=10e6)
        s.section("s", A=0.5, J=0.02, Iy=0.01, Iz=0.04)
        for i, x in enumerate((0, 3, 6), 1):
            s.node(i, (x, 0, 0))
        s.support(1, ("Ux", "Uy", "Rx", "Rz"))
        for i in (1, 2):
            s.member(i, (i, i + 1), "s", "c", winkler=(0, 36e3))
        s.member_bed("beam", (1, 2), width=1.2, stations=3)
        s.node_load("P", 2, fz=-500)
        ground = s.static_linear().case("P").member_ground("beam")
        self.assertAlmostEqual(ground.force[2], 500, 6)
        self.assertAlmostEqual(ground.moment[1], 0, 6)
        self.assertEqual(ground.about, (3, 0, 0))
        most = ground.max
        assert most is not None
        self.assertEqual(most[:2], (1, 1.0))
        self.assertAlmostEqual(ground.members[2][0].load[1], 1.2 * most[2], 6)
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        found = engine.run(json.loads((path / "member-beds.json").read_text()))
        self.assertAlmostEqual(found.case("dead").member_ground("beam").force[2], 1050e3, 3)

    def test_slab_that_lifts(self):
        """Una losa rígida en kN-m con la carga fuera del núcleo central: apoya en 3 (L/2 − e)
        con la presión en triángulo; y el ejemplo del esquema."""
        s = engine.Structure(units="kN-m")
        s.material("c", E=2e11, G=8e10)
        for i, (x, y) in enumerate([(0, 0), (6, 0), (6, 2), (0, 2)], 1):
            s.node(i, (x, y, 0))
        s.shell(1, (1, 2, 3, 4), 0.5, "c")
        s.shell_bed("bed", [1], 20e3, friction=1.0, compression_only=True)
        for node, share in ((1, -0.1), (2, 0.6), (3, 0.6), (4, -0.1)):
            s.node_load("P", node, fz=-1000 * share)
        s.allow_experimental()
        # La resultante cae en x = 7,2 m, fuera de la base.
        with self.assertRaises(engine.AnalysisError):
            s.static_nonlinear("P", 1000)
        for node in (2, 3):
            s.node_load("Q", node, fz=-400)
        for node in (1, 4):
            s.node_load("Q", node, fz=-100)
        ground = s.static_nonlinear("Q", 1000).case("Q").ground("bed")
        length = 3 * (3 - 1.8)
        self.assertAlmostEqual(ground.contact, length / 6, 3)
        self.assertAlmostEqual(ground.force[2], 1000, 4)
        self.assertAlmostEqual(ground.max[1] / (2 * 1000 / (length * 2)), 1, 2)
        self.assertEqual(ground.min[1], 0)
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        found = engine.run(json.loads((path / "slab-uplift.json").read_text()))
        self.assertLess(found.case("0.9D+W").ground("raft").contact, 1)

    def test_raft_on_layered_ground(self):
        """Una losa rígida en kN-m con la carga fuera del núcleo central: se despega, y el
        terreno equilibra fuerza y momento; y el ejemplo del esquema."""
        s = engine.Structure(units="kN-m")
        s.material("c", E=2e11, G=8e10)
        for j in range(4):
            for i in range(7):
                s.node(1 + i + 7 * j, (i, j, 0))
        shells = [100 + i + 6 * j for j in range(3) for i in range(6)]
        for shell in shells:
            i, j = (shell - 100) % 6, (shell - 100) // 6
            s.shell(shell, tuple(1 + i + a + 7 * (j + b) for a, b in
                                 ((0, 0), (1, 0), (1, 1), (0, 1))), 0.5, "c")
        for node in (4 + 7, 4 + 14):
            s.node_load("P", node, fz=-500, my=750)
        s.combination("U", {"P": 1})
        s.allow_experimental()
        raft = s.raft(shells, [(3, 20e3, 0.3, 19), (7, 60e3, 0.3, 19, 2e-5)],
                      friction=2e3).combination("U").raft
        self.assertLess(raft.contact, 1)
        self.assertAlmostEqual(raft.force[2], 1000, 4)
        self.assertAlmostEqual(sum(q.pressure for q in raft.shells), 1000, 4)
        around = sum(q.pressure * ((q.id - 100) % 6 + 0.5) for q in raft.shells)
        self.assertAlmostEqual(around, 1000 * (3 + 1.5), 4)
        for q in raft.shells:
            self.assertEqual(q.gap > 0, q.pressure == 0)
        # De varias que solo difieren por redondeo, el motor da la primera.
        self.assertAlmostEqual(raft.max_pressure[1] / max(q.pressure for q in raft.shells), 1, 8)
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        found = engine.run(json.loads((path / "raft.json").read_text()))
        self.assertEqual(found.combination("1.2D").raft.contact, 1)
        self.assertLess(found.combination("0.9D+W").raft.contact, 1)

    def test_shell_sections(self):
        """Voladizo de madera por capas en kN-m, con peso, calor, presión y carga en el borde."""
        s = engine.Structure(units="kN-m")
        s.shell_material("timber", 11e6, modulus_across=0.4e6, shear_modulus=0.69e6,
                         transverse_shear=(0.69e6, 0.05e6), expansion=(5e-6, 35e-6))
        s.layered_section("clt", [("timber", 0.04, 0), ("timber", 0.02, math.pi / 2),
                                  ("timber", 0.04, 0)])
        for i, (x, y) in enumerate([(0, 0), (2, 0), (2, 1), (0, 1)], 1):
            s.node(i, (x, y, 0))
        s.section_shell(1, (1, 2, 3, 4), "clt", axis=(1, 0, 0))
        s.fixed(1, 4)
        s.varying_pressure("wind", 1, (0, 3, 3, 0))
        s.edge_load("rail", 1, (2, 3), ((0, 0, -2), (0, 0, -4)))
        s.shell_temperature("sun", [1], 0, gradient=100)
        found = s.static_linear()
        for name, force in (("wind", -3), ("rail", 3), ("sun", 0)):
            self.assertAlmostEqual(sum(n.reactions[2] for n in found.case(name).nodes), force, 8)
        # La cara de arriba se alarga: el extremo baja.
        self.assertLess(found.case("sun").node(2).uz, 0)
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        shells = engine.run(json.loads((path / "shell-sections.json").read_text())).to_dict()["shells"]
        self.assertAlmostEqual(shells[0]["thickness"], 0.12)

    def test_slabs(self):
        """Losa sobre cuatro columnas, con barras elegidas, y su voladizo, sin secciones."""
        from mamut_engine import slabs
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        document = json.loads((path / "concrete-slabs.json").read_text())
        document["concrete_design"]["slabs"][0]["deflections"]["chords"] = [
            {"id": "C1-C2", "nodes": [1, 5]}]
        found = engine.run(document)
        floor, balcony = found.concrete_slabs
        self.assertEqual((floor.slab, balcony.slab), ("floor", "balcony"))
        assert floor.strength and floor.required[0].resisted
        self.assertLessEqual(floor.strength.utilization, 1)
        self.assertEqual(set(floor.chosen), {"along", "across"})
        self.assertTrue(all(c.enough for c in floor.chosen.values()))
        for m in floor.required:
            self.assertLessEqual(m.moment, m.resisted or 0)
            self.assertEqual(m.position, (0.0, 0.0))
        self.assertEqual((balcony.strength, balcony.chosen), (None, {}))
        assert floor.shear and floor.shear.utilization and balcony.shear
        self.assertAlmostEqual(floor.shear.utilization, floor.shear.force / 110e3)
        self.assertIsNone(balcony.shear.utilization)
        assert floor.crack_width and floor.steel_stress and floor.concrete_stress
        self.assertLessEqual(floor.crack_width.value, 0.4e-3)
        self.assertEqual(floor.steel_stress.source, "D")
        corner, edge = floor.punching
        self.assertEqual((corner.column, edge.column), ("C1", "C3"))
        self.assertAlmostEqual(corner.length, 2 * (0.4 + 0.085))
        self.assertGreater(corner.shear, 0)
        self.assertAlmostEqual(edge.resisted, 0.5e6 + 4e-4 * 420e6 / (0.1 * edge.length))
        self.assertEqual(balcony.punching, [])
        self.assertGreater(floor.steel_stress.value, floor.concrete_stress.value)
        self.assertTrue(all(m.column for m in floor.required if m.face == "top"))
        self.assertIsNone(balcony.required[0].resisted)
        # Lo que pide el punto peor sale también de slabs, con los ejes de esa lámina.
        worst = next(m for m in floor.required if (m.face, m.direction) == ("bottom", "along"))
        points = found.combination("1.2D+1.6L").shell(worst.shell).points
        mx, my, mxy = points[0][3:6]
        needed = slabs.Mesh().required(-mx, -my, -mxy)
        self.assertAlmostEqual(needed.positive[0], worst.moment)
        # Las flechas: primero los estados y después la suma.
        now, years, added = floor.deflections
        self.assertEqual([d.id for d in floor.deflections], ["all", "years", "added"])
        self.assertEqual((now.load, years.load, added.load), ("1.2D+1.6L", "D", None))
        self.assertEqual((added.cracked, added.iterations, added.shells), (None, None, None))
        assert now.shells and years.shells and now.cracked is not None
        self.assertEqual(now.cracked, max(max(s) for s in now.shells.values()))
        self.assertTrue(all(y >= n for shell in now.shells
                            for n, y in zip(now.shells[shell], years.shells[shell])))
        for node, value in added.nodes.items():
            self.assertAlmostEqual(value, years.nodes[node] - now.nodes[node], 12)
        self.assertEqual(now.nodes[now.node], now.deflection)
        chord = now.chords[0]
        self.assertEqual((chord.id, chord.length, chord.node, chord.position),
                         ("C1-C2", 6, 3, 3))
        self.assertAlmostEqual(chord.deflection,
                               now.nodes[3] - (now.nodes[1] + now.nodes[5]) / 2, 12)
        self.assertEqual(balcony.deflections, [])
        self.assertIsNone(now.members)

    def test_slabs_with_beams(self):
        """Losa en voladizo sobre una viga: con barras que ceden y la viga fisurada baja más."""
        s = engine.Structure()
        s.material("c", E=25e9, G=12.5e9)
        s.section("b", A=0.1, Iy=1e-3, Iz=1e-3, J=1e-3)
        for i in range(5):
            for j in range(2):
                s.node(1 + i + 5 * j, (i * 0.5, j * 0.5, 0))
        s.fixed(1, 6)
        for i in range(4):
            s.member(1 + i, (1 + i, 2 + i), "b", "c")
            s.shell(10 + i, (1 + i, 2 + i, 7 + i, 6 + i), 0.2, "c")
        s.node_load("q", 5, fz=-20e3)
        s.allow_experimental()
        points = [[-0.1, 0.06], [0.1, 0.06], [-0.1, -0.06], [0.1, -0.06]]

        def deflect(members: dict[str, Any], service_yield: dict[str, Any]) -> Any:
            design: Any = {
                "concretes": [{"id": "c", "service_modulus": 25e9,
                               "curve": {"kind": "block", "stress": 20e6, "depth_ratio": 0.8}}],
                "steels": [{"id": "s", "service_modulus": 2e11,
                            "curve": {"kind": "elastic_plastic", "modulus": 2e11, "yield_stress": 4e8},
                            **service_yield}],
                "sections": [{
                    "id": "strip", "concrete": "c",
                    "shape": {"kind": "rectangle", "width": 0.2, "height": 0.5},
                    "bars": [{"steel": "s", "area": 3e-4, "layout": {"kind": "points", "points": points}}],
                    "strength": {"crushing": 0.003},
                    "service": {"curvature": {"tensile_strength": 2.5e6, "persistence": 0.5}}}],
                "members": [{"members": [1, 2, 3, 4], "section": "strip", "strength": ["q"]}],
                "slabs": [{"id": "s", "along": [1, 0, 0], "strength": ["q"], "sections": ["strip", "strip"],
                           "shells": [10, 11, 12, 13],
                           "deflections": {"states": [{"id": "now", "load": "q"}], **members}}]}
            s.concrete_design(design)
            return s.static_linear().concrete_slabs[0].deflections[0]

        whole, cracked = deflect({}, {}), deflect({"with_members": [1, 2, 3, 4]}, {})
        self.assertIsNone(whole.members)
        assert cracked.members
        self.assertEqual(set(cracked.members), {1, 2, 3, 4})
        self.assertTrue(0.5 < cracked.members[1] <= 1)
        self.assertGreater(cracked.deflection, whole.deflection)
        yielded = deflect({"with_members": [1, 2, 3, 4]}, {"service_yield": 200e6})
        self.assertGreater(yielded.deflection, cracked.deflection)

    def test_foundations(self):
        """Dos zapatas con las reacciones del análisis, en SI y en kN-m."""
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        document = json.loads((path / "foundations.json").read_text())
        found = engine.run(document)
        first, second = found.footings
        assert first.pressure and first.sliding and first.settlement and first.distortion
        assert first.overturning and first.contact and second.uplift and second.pressure
        self.assertEqual((first.footing, second.footing), ("A", "B"))
        self.assertAlmostEqual(first.pressure.utilization or 0, first.pressure.pressure / 300e3)
        self.assertEqual([b.method for b in first.bearing], ["meyerhof", "vesic"])
        self.assertEqual((second.bearing, second.sliding), ([], None))
        self.assertEqual((first.unstable, second.unstable), ([], []))
        self.assertAlmostEqual(first.settlement.total,
                               first.settlement.immediate + first.settlement.consolidation)
        self.assertEqual((first.distortion.other, first.settlement.source), ("B", "dead"))
        self.assertLess(first.contact.fraction, 1.0 + 1e-12)
        strong, bare = found.concrete_footings
        self.assertTrue(all((b.utilization or 9) <= 1 for b in strong.bending))
        self.assertAlmostEqual(strong.shear[0].utilization or 0, strong.shear[0].force / 280e3)
        self.assertEqual(set(strong.chosen), {"along", "across"})
        assert strong.steel_stress and strong.crack_width and strong.concrete_stress
        self.assertGreater(strong.steel_stress.value, strong.concrete_stress.value)
        self.assertAlmostEqual(strong.punching[0].length, 2 * (0.83 + 0.93))
        self.assertEqual((bare.chosen, bare.crack_width, bare.bending[0].resisted),
                         ({}, None, None))

        s = engine.Structure(units="kN-m")
        s.material("c", E="25 GPa", G="10 GPa")
        s.section("s", A="0.16 m2", J="3e-3 m4", Iy="2e-3 m4", Iz="2e-3 m4")
        s.node(1, (0, 0, 0))
        s.node(2, (0, 0, 4))
        s.member(1, (1, 2), section="s", material="c")
        s.fixed(1)
        s.node_load("P", 2, fz=-600)
        s.allow_experimental()
        s.foundations({"footings": [{"id": "F", "node": 1, "size": [2.5, 2.0],
                                     "thickness": 0.5, "weight": 50e3, "strength": ["P"]}]})
        s.concrete_design({"footings": [{"footing": "F", "size": [0.4, 0.4],
                                         "strength": ["P"]}]})
        found = s.static_linear()
        assert found.footings[0].pressure
        self.assertAlmostEqual(found.footings[0].pressure.pressure, 650 / 5)
        self.assertAlmostEqual(found.concrete_footings[0].bending[0].moment, 120 * 1.05**2 / 2)

    def test_pile_foundations(self):
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        document = json.loads((path / "pile-foundations.json").read_text())
        found = engine.run(document)
        left, right = found.pile_groups
        self.assertEqual([load.load for load in left.loads], ["dead", "lateral"])
        # Lo contrario de la reacción, con el peso del encepado.
        reaction = found.case("dead").node(1).reactions[2]
        self.assertAlmostEqual(-left.loads[0].force[2], reaction + 22500 * 2.8**2, delta=1e-3)
        governing = right.piles[0].compression
        assert governing
        self.assertEqual(governing.source, "lateral")
        concrete = left.concrete
        assert concrete and concrete.piles[0].strength
        self.assertEqual([p.pile for p in concrete.piles], ["1", "2", "3", "4"])
        cut, section = concrete.cuts[0], left.sections[0]
        assert section.bottom
        self.assertAlmostEqual(cut.bending[0].moment, section.bottom.moment / 2.8, delta=1e-6)
        self.assertEqual([(p.column, p.pile) for p in concrete.punching],
                         [("column", None), (None, "1")])
        self.assertAlmostEqual(concrete.ties[0].utilization, left.ties[0].force / 378e3)
        self.assertEqual(concrete.unstable, [])

    def test_tower_foundations(self):
        """Dos capas, arranque, resortes de la base y flexibilidad."""
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        found = engine.run(json.loads((path / "tower-foundations.json").read_text()))
        pressed, pulled = found.footings
        self.assertEqual([b.method for b in pressed.bearing], ["meyerhof", "vesic"])
        self.assertEqual([p.method for p in pulled.pullout],
                         ["cone", "vertical_shear", "bearing_above"])
        self.assertAlmostEqual(pulled.pullout[0].demand, 130e3, delta=1e-3)
        assert pressed.springs and pulled.springs and pressed.settlement
        self.assertIsNone(pressed.springs.rotation)
        assert pulled.springs.rotation
        self.assertAlmostEqual(pressed.springs.springs["Uz"], 4.7 * 9e6 * 1.2 / 0.6, delta=1)
        row = pressed.flexibility["dead"]
        force = 420e3 - 36e3 * 2.4**2
        self.assertAlmostEqual((row[0] + row[1]) * force, pressed.settlement.total)

    def test_combined_foundations(self):
        """Una zapata con dos columnas y otras dos con viga de enlace, con espectro."""
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        found = engine.run(json.loads((path / "combined-foundations.json").read_text()))
        self.assertEqual([f.footing for f in found.footings], ["row", "edge", "inner"])
        self.assertEqual([f.unstable for f in found.footings], [[], [], []])
        row, edge = found.concrete_footings
        faces = {(b.direction, b.face): b for b in row.bending}
        # A lo largo de la fila hay una posición; en la otra dirección, una columna.
        self.assertIsNotNone(faces["along", "top"].at)
        self.assertIsNone(faces["along", "top"].node)
        self.assertIn(faces["across", "bottom"].node, (1, 2))
        self.assertEqual([p.node for p in row.punching], [1, 2])
        self.assertIsNone(edge.bending[0].node)
        strap, = found.concrete_straps
        assert strap.strength and strap.plain
        self.assertEqual((strap.strap, strap.section, strap.unstable), ("tie", "strap", []))
        self.assertLess(strap.strength.value, 1.0)
        self.assertEqual(strap.strength.source, "dead+quake")

    def test_strap_corner(self):
        """Una esquina con dos vigas de enlace: cada caso, y el diagrama con y sin sección."""
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        found = engine.run(json.loads((path / "strap-corner.json").read_text()))
        along, across = found.concrete_straps
        self.assertEqual([c.source for c in along.cases], ["dead", "push", "quake"])
        assert all(c.stable and c.strength and c.section == "" for c in along.cases)
        assert along.strength and along.cases[2].strength
        self.assertEqual(along.strength.value, along.cases[2].strength.value)
        self.assertEqual((across.section, across.strength, across.cases), ("", None, []))
        dead, _, quake = along.force_diagrams
        self.assertEqual([dead.stations[0].position, dead.stations[-1].position], [0, 1])
        self.assertEqual([s.beside for s in dead.stations if s.beside], ["before", "after"] * 3)
        assert all(s.moment[0] == s.moment[1] for s in dead.stations)
        assert any(s.shear[0] < s.shear[1] for s in quake.stations)
        # Entre las zapatas solo cae el peso de la viga, 11,25 kN/m.
        free = [s for s in dead.stations if s.beside is None and 0.9 < s.at < 3.8]
        fall = free[0].shear[0] - free[-1].shear[0]
        self.assertAlmostEqual(fall, 11250 * (free[-1].at - free[0].at), delta=1e-6)

    def test_infill_push(self):
        """El puntal de un vano y lo que empuja a sus columnas, en las unidades de la estructura."""
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        data = json.loads((path / "masonry-infill-push.json").read_text())
        found = engine.run(data)
        strut, = found.combination("G+E").struts
        self.assertEqual((strut.id, strut.member), ("bay", 5))
        column = found.concrete_members[0]
        ends = [s for s in column.stations if s.source == "G+E" and s.position in (0, 1)]
        parts = [s.infills[0] for s in ends]
        across = strut.force * 5.6 / math.hypot(5.6, 3.25)
        self.assertAlmostEqual(parts[1].shear[1] - parts[0].shear[1], across, delta=1e-6 * across)
        assert column.stirrups and column.stirrups.infills[0].id == "bay"

        s = engine.Structure(units="kN-m")
        s.allow_experimental()
        for id, x, z in ((1, 0, 0), (2, 6, 0), (3, 0, 3.5), (4, 6, 3.5)):
            s.node(id, (x, 0, z))
        s.material("c", E=25e6, G=10e6)
        s.section("bar", A=0.16)
        for id, nodes in enumerate(((1, 3), (2, 4), (3, 4), (1, 4), (2, 3)), 1):
            s.truss(id, nodes, "bar", "c")
        for id in (1, 2):
            s.support(id, ("Ux", "Uy", "Uz"))
        for id in (3, 4):
            s.support(id, ("Uy",))
        s.strut("bay", (4, 5))
        s.node_load("E", 3, fx=80)
        case = s.static_linear().case("E")
        strut, = case.struts
        self.assertEqual(strut.member, 5)
        self.assertAlmostEqual(strut.force, 80 * math.hypot(6, 3.5) / 6)
        self.assertAlmostEqual(case.member(1).stations[0][1][0], 80 * 3.5 / 6)

    def test_vibration(self):
        """Un oscilador: masa en la punta de un voladizo, con k = 3EI/L³."""
        k, mass, force = 3 * 2e6 / 4**3, 500.0, 1500.0
        w = math.sqrt(k / mass)
        natural, ratio = w / (2 * math.pi), 0.05
        for units, newton in (("SI", 1.0), ("kN-m", 1e-3)):
            s = engine.Structure(dim=2, units=units)
            s.node(1, (0, 0))
            s.node(2, (0, 4))
            s.fixed(1)
            s.material("m", E=2e10 * newton)
            s.section("s", A=1.0, I=1e-4)
            s.member(1, (1, 2), "s", "m")
            s.mass(2, ux=mass * newton)
            s.node_load("P", 2, fx=force * newton)
            s.allow_experimental()

            sudden = s.time_history(1, time_step=0.02, steps=51, damping=0.0, nodes=[2],
                                    forces=[("P", [(0, 1), (9, 1)])], released=[("P", 0.5)])
            history = sudden.time_history
            assert history and history.initial_energy
            self.assertAlmostEqual(history.initial_energy[0] or 0, 1.0)
            for i, row in enumerate(history.node(2).displacements):
                self.close(row[0], force / k * (1 - 0.5 * math.cos(w * 0.02 * i)), 1e-8)
            direct = s.time_history(time_step=0.02, steps=51, nodes=[2], direct={"substeps": 20},
                                    forces=[("P", [(0, 1), (9, 1)])],
                                    dampers=[("d", (2,), (1, 0), 100.0 * newton)]).time_history
            assert direct
            self.assertEqual((len(direct.dampers["d"]), len(direct.energy)), (51, 51))
            self.assertRaises(ValueError, s.time_history, 1, time_step=0.02, steps=9,
                              damping=0.0, dampers=[("d", (2,), (1, 0), 1.0)])

            steady = s.harmonic(1, [natural], [{"case": "P", "factor": 1}], damping=ratio,
                                nodes=[2], members=[1]).harmonic
            assert steady
            self.close(steady.node(2).displacements.amplitude[0][0], force / k / (2 * ratio), 1e-6)
            self.close(steady.base_force.amplitude[0][0], force * newton / (2 * ratio), 1e-6)
            self.assertAlmostEqual(steady.node(2).displacements.phase[0][0], -math.pi / 2)

            density = [(0, 0.02), (50 * natural, 0.02)]
            noise = s.random_vibration(1, damping=ratio, duration=600, nodes=[2],
                                       sources=[("s", "P", density)])
            spread = force / k * math.sqrt(0.02 * math.pi * natural / (4 * ratio))
            self.close(noise.case("rms").node(2).ux, spread, 1e-5)
            assert noise.random_vibration
            self.close(noise.random_vibration.base_force.rms[0], k * spread * newton, 1e-5)
            self.assertRaises(ValueError, s.random_vibration, 1, damping=ratio, duration=600,
                              gusts=[("P", (0, 4), 20, density)])

            crossed = s.moving_loads([1], (1, 0), spacing=0.5, trains={"t": [(0, force * newton)]},
                                     crossings={"a": "t"}, controls={"tip": (2, "Ux")})
            assert crossed.moving_loads
            top, _ = crossed.moving_loads.crossing("a").control("tip")
            self.close(top.value, force / k, 1e-9)
            self.close(top.front, 4.0)
            self.close(crossed.case(top.case).node(2).ux, top.value)
            self.close(crossed.moving_loads.influence("tip")[-1], 1 / (k * newton), 1e-9)

            steps = s.footfall(1, "P", [(1, 0.4)], [natural], damping=ratio, nodes=[2]).footfall
            assert steps and steps.worst
            self.close(steps.worst["rms"], 0.4 * force / mass / (2 * ratio) / math.sqrt(2), 1e-6)

        # Sin modelo.
        found, = vibration.response_spectrum([1.0, 1.0], time_step=1e-3, periods=[0.0], damping=0)
        self.close(found.acceleration, 1.0)
        cycles = vibration.rainflow([0, 100, 0])
        self.assertEqual(sum(c.count for c in cycles), 1.0)
        curve = vibration.SnCurve.power(range=100, cycles=1e6, slope=3)
        self.close(curve.damage(cycles), 1e-6, 1e-9)
        self.close(vibration.equivalent_range(cycles, slope=3), 100.0, 1e-9)

    def test_nonlinear_history(self):
        """Una columna con una rótula abajo, sacudida hasta que fluye: V = M/L."""
        shake = [6 * math.sin(0.3 * i) for i in range(60)]
        for units, newton in (("SI", 1.0), ("kN-m", 1e-3)):
            s = engine.Structure(dim=3, units=units)
            s.node(1, (0, 0, 0))
            s.node(2, (0, 0, 4))
            s.fixed(1)
            s.material("m", E=2e11 * newton, G=8e10 * newton)
            s.section("s", A=1e-2, J=1e-5, Iy=1e-4, Iz=1e-4)
            s.hinge("h", [(0, (9e4 * newton,) * 2, (9e4 * newton,) * 2)], exponent=2,
                    curve_y=[(0, 1)], curve_z=[(0, 1)], repeated=0)
            s.member(1, (1, 2), "s", "m", hinge_i="h")
            s.mass(2, ux=2e4 * newton, uy=2e4 * newton, uz=2e4 * newton)
            s.allow_experimental()
            found = s.time_history(1, time_step=0.02, motions=[((1, 0, 0), shake)], damping=0.02,
                                   nodes=[2], direct={}, nonlinear={},
                                   dampers=[("d", (2,), (1, 0, 0), 2e3 * newton, 0.5)])
            history = found.time_history
            assert history and history.stopped is None
            self.assertGreater(history.iterations, 60)
            top = max(abs(row[0]) for row in history.base_shear)
            self.close(top, 9e4 * newton / 4, 1e-6)
            for force, row in zip(history.dampers["d"], history.node(2).velocities):
                self.close(abs(force), 2e3 * newton * math.sqrt(abs(row[0])), 2.0 * newton)
            self.assertIsNone(history.histories)
            self.assertEqual((history.energy_groups, history.hinge_energy), ({}, []))
            s.story("1", 0, 4)
            own = {"histories": {"every": 7, "hinges": [{"member": 1, "end": "i"}],
                                 "stories": True},
                   "energy_groups": [{"id": "columna", "members": [1], "dampers": ["d"]}],
                   "rotation_limit": 0.1}
            same = s.time_history(1, time_step=0.02, motions=[((1, 0, 0), shake)], damping=0.02,
                                  nodes=[2], direct={}, nonlinear=own,
                                  dampers=[("d", (2,), (1, 0, 0), 2e3 * newton, 0.5)]).time_history
            assert same and same.histories and same.stopped is None
            self.assertEqual(same.energy, history.energy)
            states = same.histories
            self.assertEqual(states.index, [0, 7, 14, 21, 28, 35, 42, 49, 56, 59])
            hinge = states.hinge(1, "i")
            self.close(max(abs(m) for row in hinge.moment for m in row), 9e4 * newton, 1e-6)
            self.close(max(hinge.usage), 1.0, 1e-9)
            for index, drift in zip(states.index, states.stories["1"].drift_x):
                self.close(drift, same.node(2).displacements[index][0] / 4, 1e-9)
            with self.assertRaises(KeyError):
                states.hinge(1, "j")
            group = same.energy_groups["columna"]
            self.assertEqual(len(group.work), 60)
            # Solo hay una barra, que gasta en su rótula casi todo lo que no guarda.
            for work, row in zip(group.work, same.energy):
                self.close(work, row[1], 1e-6 * newton)
            self.assertGreater(same.hinge_energy[-1], 0.5 * group.work[-1])
            self.assertLess(group.damped[-1], same.energy[-1][2])
            first = hinge.first_turn
            assert first is not None
            self.assertTrue(states.index[0] < first < 59)
            self.assertEqual([t > 0 for t in hinge.traveled], [i >= first for i in states.index])
            self.assertEqual((history.periods, history.damping_ratios), ([], []))

            # El amortiguamiento de la parte elástica no suma al momento de la rótula.
            own = {"histories": {"hinges": [{"member": 1, "end": "i"}]}, "damping_state": "rest"}
            soft = s.time_history(
                1, time_step=0.02, motions=[((1, 0, 0), shake)], damping=0.0, nodes=[2], direct={},
                nonlinear=own, rotation_dampers=[("giro", (1, 2), (0, 1, 0), 3e3 * newton)],
                part_damping=[{"members": [1], "stiffness": 0.005, "elastic_part": True}],
            ).time_history
            assert soft and soft.histories
            stiffness = 3 * 2e11 * 1e-4 / 4 ** 3
            self.close(soft.periods[0], 2 * math.pi * math.sqrt(2e4 / stiffness), 1e-6)
            self.assertEqual(soft.damping_ratios, [0.0, 0.0])  # Vibra igual en X y en Y.
            self.close(max(soft.histories.hinge(1, "i").usage), 1.0, 1e-9)
            for moment, row in zip(soft.dampers["giro"], soft.node(2).velocities):
                self.close(moment, 3e3 * newton * row[4], 1e-6 * newton)

    def test_isolators(self):
        """Un bloque sobre un aislador, a tierra, y un disipador que fluye a su lado."""
        for units, newton in (("SI", 1.0), ("kN-m", 1e-3)):
            weight, friction, radius = 1e6 * newton, 0.05, 2.0
            for kind, own, force in (
                    ("rubber", {"stiffness": 1e6 * newton}, 1e5 * newton),
                    ("lead_rubber", {"stiffness": 1e6 * newton, "initial_stiffness": 1e7 * newton,
                                     "strength": 5e4 * newton}, 1.5e5 * newton),
                    ("friction_pendulum", {"radius": radius, "friction": friction,
                                           "initial_stiffness": 1e8 * newton},
                     weight * (0.1 / radius + friction))):
                s = engine.Structure(dim=3, units=units)
                s.node(1, (0, 0, 1))
                s.support(1, ("Rx", "Ry", "Rz"))
                s.isolator(1, (1,), kind, vertical_stiffness=2e9 * newton, **own)  # type: ignore[arg-type]
                s.yielding_spring(2, (1,), (1, 0, 0), stiffness=1e7 * newton,
                                  yield_force=2e4 * newton, hardening=0.0)
                s.node_load("W", 1, fz=-weight)
                s.node_load("P", 1, fx=1.0)
                s.allow_experimental()
                found = s.pushover("P", (1, "Ux"), [0.1], step=0.02, gravity=["W"],
                                   second_order=False)
                self.close(found.pushover.steps[-1].load_factor, force + 2e4 * newton, 1e-6)
                state = found.case("final").member(1).isolator
                assert state
                self.close(state.force[0], force, 1e-6)
                self.close(state.displacement[0], 0.1, 1e-9)
                self.close(state.axial_force, -weight, 1e-6)
                assert found.case("final").member(2).isolator is None
        # Con todas sus formas, el análisis rápido es la integración directa.
        s.mass(1, ux=1e5 * newton, uy=1e5 * newton)
        shake = [3 * math.sin(0.2 * i) for i in range(60)]
        fast, direct = (s.time_history(motions=[((1, 0, 0), shake)], time_step=0.02, nodes=[1],
                                       static_loads=["W"], direct={}, nonlinear=own).time_history
                        for own in ({"ritz_tolerance": 0.01}, {}))
        assert fast and direct
        assert fast.ritz_residual is not None and fast.ritz_residual < 1e-9
        error = fast.ritz_error
        assert error is not None and error.settled and error.accelerations < 1e-9
        self.assertEqual(fast.ritz_vectors, error.reference)
        self.assertIsNone(direct.ritz_error)
        for a, b in zip(fast.node(1).displacements, direct.node(1).displacements):
            self.assertAlmostEqual(a[0], b[0], delta=1e-8)

    def test_toml(self):
        s = engine.Structure(dim=2)
        s.node(1, (0, 0))
        s.node(2, (4, 0))
        s.material("steel", E=200e9)
        s.section("beam", A=0.01, I=8e-5)
        s.member(1, (1, 2), "beam", "steel")
        s.fixed(1)
        s.node_load("Q", 2, fy=-12e3)
        text = s.model({"method": "linearStatic"}).to_toml()
        self.assertIn("[[nodes]]", text)
        found = engine.run(engine.Model.from_toml(text))
        self.assertEqual(found.case("Q").node(2).uy, s.static_linear().case("Q").node(2).uy)
        with self.assertRaises(engine.InvalidInputError) as caught:
            engine.Model.from_toml(text.replace("[[nodes]]", "[[nodes", 1))
        self.assertEqual(caught.exception.code, "CLI-E-DOCUMENT")
        self.assertIn("line", str(caught.exception))

    def test_retaining_walls(self):
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        document = json.loads((path / "retaining-walls.json").read_text())
        s = engine.Structure(units="N-mm")
        s.allow_experimental()
        found = s.run(document["analyses"][0]).retaining_walls
        same = engine.run(document).retaining_walls
        self.assertEqual([w.wall for w in found], ["road", "canal", "clay"])
        wall, si = found[0], same[0]
        assert wall.sliding and si.sliding and wall.pressure and si.pressure
        self.assertAlmostEqual(wall.sliding.demand * 1e3, si.sliding.demand, places=4)
        self.assertAlmostEqual(wall.pressure.pressure * 1e6, si.pressure.pressure, places=4)
        self.assertAlmostEqual(wall.bearing[0].area / 1e3, si.bearing[0].area)
        case, plain = wall.cases[1], si.cases[1]
        assert case.from_toe and plain.from_toe and case.pressures
        self.assertAlmostEqual(case.from_toe / 1e3, plain.from_toe)
        self.assertEqual((wall.unstable, found[2].concrete), ([], []))
        parts = {(p.part, p.height) for p in wall.concrete}
        self.assertEqual(parts, {("stem", 0.0), ("stem", 2000.0), ("toe", None),
                                 ("heel", None), ("key", None)})
        stem, bare = wall.concrete[0], si.concrete[0]
        assert stem.chosen and stem.shear and stem.steel_stress and bare.steel_stress
        self.assertTrue(stem.chosen.enough and (stem.shear.utilization or 9) <= 1)
        self.assertEqual(stem.bending[0].face, "back")
        self.assertAlmostEqual(stem.bending[0].moment, bare.bending[0].moment, places=4)
        self.assertAlmostEqual(stem.bending[0].axial * 1e3, bare.bending[0].axial, places=4)
        self.assertAlmostEqual(stem.steel_stress.value * 1e6, bare.steel_stress.value, places=2)

    def test_gravity_and_propped_walls(self):
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        document = json.loads((path / "gravity-walls.json").read_text())
        s = engine.Structure(units="N-mm")
        s.allow_experimental()
        found, si = s.run(document["analyses"][0]), engine.run(document)
        self.assertEqual([w.wall for w in found.retaining_walls],
                         ["gabions", "mass", "counterforts", "tied", "geogrids", "strips"])
        soil, bare_soil = (r.retaining_walls[4].reinforcement for r in (found, si))
        assert soil and bare_soil and soil.base and bare_soil.base
        layer, plain_layer = soil.layers[0], bare_soil.layers[0]
        assert layer.tension and plain_layer.tension and layer.pullout
        self.assertAlmostEqual(layer.embedded_length / 1e3, plain_layer.embedded_length)
        self.assertAlmostEqual(layer.tension.demand * 1e3, plain_layer.tension.demand, places=4)
        self.assertAlmostEqual(soil.base.pressure * 1e6, bare_soil.base.pressure, places=4)
        joint, plain = (r.retaining_walls[0].joints[0] for r in (found, si))
        assert joint.compression and plain.compression and joint.shear and plain.shear
        self.assertEqual(joint.thickness, 2500)
        self.assertAlmostEqual(joint.compression.stress * 1e6, plain.compression.stress, places=4)
        self.assertAlmostEqual(joint.shear.demand * 1e3, plain.shear.demand, places=4)
        held, bare = (r.retaining_walls[2].counterforts for r in (found, si))
        assert held and bare and held.heel_pull and bare.heel_pull
        self.assertEqual([m.face for m in held.stem], ["back", "front", "back", "front"])
        self.assertAlmostEqual(held.stem[0].at / 1e3, bare.stem[0].at)
        self.assertAlmostEqual(held.sections[0].moment / 1e3, bare.sections[0].moment, places=3)
        self.assertAlmostEqual(held.heel_pull.pull * 1e3, bare.heel_pull.pull, places=4)
        wall, same = found.propped_walls[0], si.propped_walls[0]
        self.assertEqual([c.seismic_method for c in wall.cases], [
            None, "wood", "ostadan", "seed_whitman", "candia_sitar", "mononobe_okabe"])
        case, plain_case = wall.cases[1], same.cases[1]
        self.assertAlmostEqual(case.supports[1].reaction * 1e3, plain_case.supports[1].reaction,
                               places=4)
        self.assertAlmostEqual(case.spans[1].back.depth / 1e3, plain_case.spans[1].back.depth)
        assert wall.pressure and same.pressure and case.footing
        self.assertAlmostEqual(wall.pressure.pressure * 1e6, same.pressure.pressure, places=4)
        self.assertEqual([p.depth for p in wall.concrete], [1500, 3000, 6400])

    def test_connections(self):
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        document = json.loads((path / "connections.json").read_text())
        s = engine.Structure(units="N-mm")
        s.allow_experimental()
        found = s.run(document["analyses"][0]).connections
        si = engine.run(document).connections
        assert found.governing and found.governing.piece
        self.assertEqual((found.governing.piece, found.governing.limit), ("hanger", "flange"))
        self.assertEqual(found.unstable, [])
        group, plain = found.groups[1], si.groups[1]
        for a, b in zip(group.actions[0].bolts[0], plain.actions[0].bolts[0]):
            self.assertAlmostEqual(a, b, places=6)
        self.assertAlmostEqual(group.actions[0].welds[0][0][1] * 1e3,
                               plain.actions[0].welds[0][0][1], places=4)
        assert group.stiffness and plain.stiffness
        self.assertAlmostEqual(group.stiffness[0][0] * 1e3 / plain.stiffness[0][0], 1.0)
        self.assertAlmostEqual(group.stiffness[5][5] / 1e3 / plain.stiffness[5][5], 1.0)
        base, bare = found.base_plates[0].actions[1].state, si.base_plates[0].actions[1].state
        assert base and bare and base.compression_at and bare.compression_at
        self.assertAlmostEqual(base.peak_pressure * 1e6 / bare.peak_pressure, 1.0)
        self.assertAlmostEqual(base.compression_at[0] / 1e3, bare.compression_at[0])
        self.assertAlmostEqual(found.end_plates[0].strength / 1e3, si.end_plates[0].strength,
                               places=6)
        splice = found.splices[0].actions[1]
        assert splice.governing
        self.assertEqual((splice.governing.limit, splice.governing.piece), ("top_flange", None))
        joint = found.joints[0].actions[0]
        assert joint.rotation and len(joint.curve) == 3
        self.assertEqual(engine.run(document).retaining_walls, [])
        pieces = [p for name in document["analyses"][0]["options"] for p in getattr(found, name)]
        self.assertTrue(all(p.id and p.actions and p.governing for p in pieces))
        self.assertEqual(found.groups[0].limits, [])
        listed = s.run({**document["analyses"][0], "options": {
            **document["analyses"][0]["options"], "all_limits": True}}).connections
        for piece in (p for name in document["analyses"][0]["options"] for p in getattr(listed, name)):
            for limit in piece.limits:
                self.assertAlmostEqual(limit.demand / limit.strength, limit.utilization)
        moment, = [m for m in listed.end_plates[0].limits if m.action == found.end_plates[0].governing.action]
        self.assertEqual((moment.limit, moment.quantity), ("plate", "moment"))
        self.assertAlmostEqual(moment.strength, listed.end_plates[0].strength, places=3)

    def test_base_plate_anchorage(self):
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        document = json.loads((path / "base-plate-anchorage.json").read_text())
        s = engine.Structure(units="kN-m")
        s.allow_experimental()
        plate = s.run(document["analyses"][0]).connections.base_plates[0]
        found, bare_plate = plate.actions[1], engine.run(document).connections.base_plates[0]
        self.assertEqual([c.limit for c in plate.limits], [c.limit for c in bare_plate.limits])
        for own, bare in zip(plate.limits, bare_plate.limits):
            scale = 1.0 if own.quantity is None else 1e3
            self.assertAlmostEqual(own.demand * scale, bare.demand, places=5)
        limits = [c for c in plate.limits if c.action == found.action]
        cone = next(c for c in limits if c.limit == "anchor_concrete_breakout_tension")
        assert cone.body and found.governing and found.base_shear
        body = cone.body
        self.assertAlmostEqual(
            body.single * body.area / body.full_area * body.eccentricity_factor
            * body.edge_factor * body.splitting_factor * body.thickness_factor, cone.strength)
        self.assertEqual(found.governing.utilization, max(c.utilization for c in limits))
        shear = [sum(a.shear[i] for a in found.anchor_forces) for i in (0, 1)]
        self.assertAlmostEqual(
            math.hypot(shear[0] + found.base_shear.lugs[0][0], shear[1])
            + found.base_shear.friction, math.hypot(70.0, 20.0), places=2)

    def test_steel_connections(self):
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        document = json.loads((path / "steel-connections.json").read_text())
        s = engine.Structure(units="N-mm")
        s.allow_experimental()
        found = s.run(document["analyses"][0]).connections
        si = engine.run(document).connections
        names = [n for n in document["analyses"][0]["options"] if n != "all_limits"]
        pieces = [p for n in names for p in getattr(found, n)]
        self.assertTrue(all(p.id and p.actions and p.governing and p.limits for p in pieces))
        for limit in (x for p in pieces for x in p.limits):
            self.assertAlmostEqual(limit.demand / limit.strength, limit.utilization)
        hinge, plain = found.beam_hinges[0], si.beam_hinges[0]
        self.assertAlmostEqual(hinge.modulus / 1e9 / plain.modulus, 1.0)
        self.assertAlmostEqual(hinge.moment / 1e3 / plain.moment, 1.0)
        side, bare = hinge.actions[0].with_gravity, plain.actions[0].with_gravity
        self.assertAlmostEqual(side.face_shear / bare.face_shear, 1.0)
        self.assertAlmostEqual(side.axis_moment / 1e3 / bare.axis_moment, 1.0)
        joint, same = found.column_beams[0].actions[0], si.column_beams[0].actions[0]
        assert joint.ratio
        self.assertAlmostEqual(joint.columns / joint.beams, joint.ratio)
        self.assertAlmostEqual(joint.columns / 1e3 / same.columns, 1.0)
        tubes, equal = found.tube_joints[0].actions[0], si.tube_joints[0].actions[0]
        self.assertAlmostEqual(tubes.normal[0] / equal.normal[0], 1.0)
        self.assertEqual(found.tube_faces[0].states[0].chord_factor,
                         si.tube_faces[0].states[0].chord_factor)
        through = found.shear_plates[0].actions[0].faces
        assert through
        self.assertAlmostEqual(through[0][1] + through[1][1], -130e3, places=6)
        part, other = found.joints[0].components[0][0], si.joints[0].components[0][0]
        self.assertAlmostEqual(part.stiffness * 1e3 / other.stiffness, 1.0)
        self.assertAlmostEqual(part.strength / other.strength, 1.0)
        turn, start = found.joints[0].actions[0], si.joints[0].actions[0]
        assert turn.secant_stiffness and start.secant_stiffness
        self.assertAlmostEqual(turn.secant_stiffness / 1e3 / start.secant_stiffness, 1.0)

    def test_steel_connection_paths(self):
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        document = json.loads((path / "steel-connection-paths.json").read_text())
        s = engine.Structure(units="N-mm")
        s.allow_experimental()
        found = s.run(document["analyses"][0]).connections
        si = engine.run(document).connections
        assert found.governing
        self.assertLess(found.governing.utilization, 1.0)
        joints, plain = found.tube_joints, si.tube_joints
        self.assertIsNone(joints[0].overlap)
        self.assertEqual(joints[1].overlap, plain[1].overlap)
        assert joints[1].foot and plain[1].foot
        self.assertAlmostEqual(joints[1].foot / 1e3 / plain[1].foot, 1.0)
        turned, same = joints[1].actions[0].face_moment, plain[1].actions[0].face_moment
        assert turned and same
        self.assertAlmostEqual(turned / 1e3 / same, 1.0)
        for own, other in zip(found.round_joints, si.round_joints, strict=True):
            state, bare = own.actions[0], other.actions[0]
            self.assertAlmostEqual(state.normal[0] / bare.normal[0], 1.0)
            self.assertEqual(state.chord_factor, bare.chord_factor)
            assert own.governing and own.limits
        self.assertIn("ring", [x.limit for x in found.round_joints[0].limits])
        self.assertIn("chord_fit", [x.limit for x in found.round_joints[1].limits])

    def test_steel_connection_details(self):
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        document = json.loads((path / "steel-connection-details.json").read_text())
        s = engine.Structure(units="N-mm")
        s.allow_experimental()
        found = s.run(document["analyses"][0]).connections
        si = engine.run(document).connections
        panel, plain = found.panels[0].actions[0], si.panels[0].actions[0]
        plate, bare = panel.doublers[0], plain.doublers[0]
        self.assertAlmostEqual(plate.shear / bare.shear, 1.0)
        self.assertAlmostEqual(plate.flow * 1e3 / bare.flow, 1.0)
        self.assertAlmostEqual(bare.flow * 0.32 / bare.shear, 1.0)
        layout, meters = found.layouts[0], si.layouts[0]
        self.assertEqual((layout.id, layout.unmet, found.unmet), ("tab", [], []))
        for size, other in zip(layout.sizes, meters.sizes, strict=True):
            self.assertAlmostEqual(size.value, other.value * 1e3)
            self.assertEqual((size.size, size.meets), (other.size, other.meets))
        self.assertAlmostEqual(layout.sizes[0].value, 75.0)
        self.assertAlmostEqual(layout.sizes[0].limit or 0, 53.5)
        node = found.balances[0]
        self.assertEqual((node.id, node.unmet), ("truss node", []))
        self.assertAlmostEqual(node.actions[0].force[1], 0.0)
        self.assertAlmostEqual(node.actions[0].moment[2] / 1e3,
                               si.balances[0].actions[0].moment[2])
        bars = found.base_plates[0].actions[0].reinforcement
        meters_bars = si.base_plates[0].actions[0].reinforcement
        assert bars and meters_bars and meters_bars.offset is not None
        self.assertEqual(len(bars.bars), 4)
        self.assertAlmostEqual(bars.offset or 0, meters_bars.offset * 1e3)
        self.assertAlmostEqual(bars.shear[0] / (60e3 / 4 * 1.125), 1.0)
        ribbed = found.end_plates[0]
        self.assertAlmostEqual(ribbed.limits[0].demand / (520e6 + 125e3 * 296), 1.0)
        self.assertAlmostEqual(ribbed.limits[0].strength, ribbed.strength)

    def test_cables_and_lines(self):
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        document = json.loads((path / "cable-network.json").read_text())
        s = engine.Structure(units="kN-m")
        s.allow_experimental()
        found = s.run(document["analyses"][0]).cable_networks
        same = engine.run(document).cable_networks
        self.assertEqual([n.network for n in found], ["truss", "steep", "mast", "canopy", "stay"])
        path_of = found[0].cases[2]
        self.assertEqual([c.kind for c in path_of.critical], ["limit", "limit"])
        self.assertEqual([p.passed_critical for p in found[0].cases[0].points],
                         [False, False, True])
        self.assertEqual([b.side for b in found[1].cases[0].branches], [1, -1])
        point, plain = found[2].cases[1].points[0], same[2].cases[1].points[0]
        self.assertTrue(point.stable)
        self.assertAlmostEqual(point.members[1].forces[1] * 1e3, plain.members[1].forces[1], 6)
        self.assertAlmostEqual(point.nodes[1].displacement[0], plain.nodes[1].displacement[0])
        peak = found[2].members[1].tension
        assert peak and peak.utilization and found[4].form
        self.assertLess(peak.utilization, 1.0)
        self.assertIsNone(found[4].form.members[0].unstressed_length)

        document = json.loads((path / "power-lines.json").read_text())
        line, si = s.run(document["analyses"][0]).power_lines[0], engine.run(document).power_lines[0]
        self.assertEqual([p.towers for p in line.sections], [("T1", "T4"), ("T4", "T5")])
        self.assertAlmostEqual(line.states[1].spans[0].tension * 1e3, si.states[1].spans[0].tension, 6)
        self.assertEqual((len(line.states[3].spans), len(line.states[0].spans[0].points)), (3, 3))
        assert line.worst_swing and line.worst_tension and line.worst_sag
        self.assertEqual((line.worst_swing.source, line.worst_swing.tower), ("broken", "T2"))

    def test_tanks_silos_and_dams(self):
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        found, same = [], []
        for name in ("tanks", "silos", "gravity-dams"):
            document = json.loads((path / f"{name}.json").read_text())
            s = engine.Structure(units="N-mm")
            s.allow_experimental()
            found.append(s.run(document["analyses"][0]))
            same.append(engine.run(document))
        wall, si = found[0].tank_walls[0], same[0].tank_walls[0]
        self.assertEqual(list(wall.cases), ["full", "empty", "hot"])
        self.assertAlmostEqual(wall.cases["full"][6].moment, si.cases["full"][6].moment, places=4)
        assert wall.hoop_tension and si.hoop_tension
        self.assertAlmostEqual(wall.hoop_tension.value * 1e3, si.hoop_tension.value, places=4)
        self.assertAlmostEqual(wall.hoop_tension.depth / 1e3, si.hoop_tension.depth)
        cells = found[0].tank_cells[0]
        self.assertEqual((cells.panels[1].side, cells.panels[1].neighbor), ("max_x", (2, 1)))
        self.assertAlmostEqual(cells.fillings[0].floors[0] * 1e6, 9810 * 3.6)
        uplift = found[0].tank_flotation[0].uplift
        assert uplift
        # Con menos agua, pero vacío, está más cerca de flotar.
        self.assertAlmostEqual(uplift.demand, 9810 * 70 * 2, places=4)
        pool, plain = found[0].tank_liquids[0], same[0].tank_liquids[0]
        assert pool.wave and plain.wave and pool.wave.utilization
        self.assertAlmostEqual(pool.mass * 1e3, 216e3)
        self.assertAlmostEqual(pool.wave.value / 1e3, plain.wave.value)
        self.assertAlmostEqual(pool.motions[0].wall[6].at, 3000)
        tower, plain = found[0].elevated_tanks[0], same[0].elevated_tanks[0]
        self.assertAlmostEqual(tower.moment.value / 1e3, plain.moment.value, places=3)

        cone, wedge = (found[1].silos[i].hopper for i in (0, 2))
        plain_cone, plain_wedge = (same[1].silos[i].hopper for i in (0, 2))
        assert cone and wedge and plain_cone and plain_wedge
        self.assertAlmostEqual(cone.wall_force.value, plain_cone.wall_force.value, places=4)
        self.assertAlmostEqual(wedge.wall_force.value * 1e3, plain_wedge.wall_force.value,
                               places=4)
        self.assertIsNone(found[1].silos[3].hopper)

        dam, plain = found[2].gravity_dams[0], same[2].gravity_dams[0]
        self.assertEqual(dam.governs.section, plain.governs.section)
        base, si_base = dam.sections[0], plain.sections[0]
        assert base.sliding and si_base.sliding and base.compression and si_base.compression
        self.assertAlmostEqual(base.length, 38000)
        self.assertAlmostEqual(base.sliding.demand * 1e3, si_base.sliding.demand, places=3)
        self.assertAlmostEqual(base.compression.stress * 1e6, si_base.compression.stress, places=3)
        self.assertEqual(base.actions[0].action, "weight")

    def test_masonry(self):
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        document = json.loads((path / "masonry.json").read_text())
        s = engine.Structure(units="N-mm")
        s.allow_experimental()
        found = s.run(document["analyses"][0]).masonry
        same = engine.run(document).masonry
        house, si = found.buildings[0], same.buildings[0]
        self.assertEqual([b.building for b in found.buildings], ["house", "adobe"])
        assert house.governing and si.governing and house.stories[0].center
        self.assertEqual(house.governing, si.governing)
        story = house.stories[house.governing.story]
        wall = next(w for w in story.walls if w.wall == house.governing.wall)
        pier = wall.piers[house.governing.pier]
        self.assertEqual((pier.utilization, pier.mode, pier.source),
                         (house.governing.utilization, house.governing.mode,
                          house.governing.source))
        self.assertEqual(pier.strength, min(pier.modes.values()))
        plain = si.stories[0].walls[0]
        self.assertAlmostEqual(house.stories[0].walls[0].forces[1].moment / 1e3,
                               plain.forces[1].moment, places=4)
        self.assertIsNone(found.buildings[1].stories[0].center)
        infill, bare = found.infills[0], same.infills[0]
        assert infill.frame and bare.frame and infill.worst
        self.assertAlmostEqual(infill.width / 1e3, bare.width)
        self.assertAlmostEqual(infill.frame.column.moments[0] / 1e3, bare.frame.column.moments[0],
                               places=4)
        self.assertAlmostEqual(found.arches[0].pressure * 1e6, same.arches[0].pressure, places=4)
        self.assertEqual([p.side for p in found.panels[0].pieces], ["left", "right", "bottom"])
        self.assertEqual(len(found.facades[0].mechanisms[0].curve), 6)
        self.assertEqual(found.slender_walls[0].demands[1].source, "wind")
        self.assertEqual(set(found.perforated_walls[0].demands), {"storm"})
        self.assertIsNone(found.piers[2].worst)

    def test_steel_members(self):
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        document = json.loads((path / "steel-members.json").read_text())
        s = engine.Structure(units="N-mm")
        s.allow_experimental()
        found, same = s.run(document["analyses"][0]), engine.run(document)
        profile, si = found.steel_profiles[0], same.steel_profiles[0]
        self.assertAlmostEqual(profile.iz / 1e12, si.iz)
        self.assertAlmostEqual(profile.warping / 1e18, si.warping)
        self.assertAlmostEqual(profile.walls[0][0] / 1e3, si.walls[0][0])
        self.assertEqual([m.id for m in found.steel_members],
                         ["beam", "rafter", "brace", "post", "purlin"])
        beam, plain = found.steel_members[0], same.steel_members[0]
        self.assertTrue(beam.enough and (beam.utilization or 9) <= 1)
        worst = max(beam.checks, key=lambda c: c.utilization)
        self.assertEqual((worst.check, worst.utilization), (beam.cause, beam.utilization))
        for check, bare in zip(beam.checks, plain.checks):
            if check.check == "bending_strong":
                assert check.resisted and bare.resisted
                self.assertAlmostEqual(check.resisted / bare.resisted, 1e3)
        self.assertEqual([s.range for s in beam.spans], [(0.0, 0.5), (0.5, 1.0)])
        self.assertIsNone(found.steel_members[1].enough)

    def test_profiles_with_their_shear_areas(self):
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        document = json.loads((path / "profile-properties.json").read_text())
        s = engine.Structure(units="N-mm")
        s.allow_experimental()
        web, beam = s.run(document["analyses"][0]).steel_profiles[:2]
        assert web.elastic_shear_areas and beam.elastic_shear_areas
        self.assertAlmostEqual(beam.elastic_shear_areas[0], 600 * 300 * 5 / 6, places=3)
        self.assertEqual(web.elastic_shear_areas, web.principal_shear_areas)
        self.assertGreater(web.iz, web.iy)

    def test_steel_design(self):
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        document = json.loads((path / "steel-design.json").read_text())
        frame = engine.Structure(units="N-mm")
        frame.allow_experimental()
        frame.material("steel", E=210e3, G=80770)
        frame.section("I400", A=8450, Iy=1.318e7, Iz=2.313e8, J=5.1e5)
        frame.node(1, (0, 0, 0))
        frame.node(2, (0, 0, 4000))
        frame.member(1, (1, 2), "I400", "steel")
        frame.fixed(1)
        frame.node_load("push", 2, fx=5000, fz=-1e5)
        design = document["steel_design"]
        design["members"] = [{**design["members"][0], "members": [1], "strength": ["push"]}]
        frame.steel_design(design)
        member, = frame.static_linear().steel_members
        self.assertEqual((member.member, member.id), (1, None))
        compression = next(c for c in member.checks if c.check == "compression")
        assert compression.demand is not None
        self.assertAlmostEqual(compression.demand, -1e5, places=3)

    def test_connection_design(self):
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        document = json.loads((path / "connection-design.json").read_text())
        base = next(p for p in document["connection_design"]["pieces"]["base_plates"])
        column = engine.Structure(units="N-mm")
        column.allow_experimental()
        column.material("steel", E=210e3, G=80770)
        column.section("I400", A=8450, Iy=1.318e7, Iz=2.313e8, J=5.1e5)
        column.node(1, (0, 0, 0))
        column.node(2, (0, 0, 4000))
        column.member(1, (1, 2), "I400", "steel")
        column.fixed(1)
        column.node_load("push", 2, fx=5000, fz=-1e5)
        with self.assertWarns(engine.UnitsWarning):
            column.connection_design({"pieces": {"base_plates": [base]}, "checks": [
                {"id": "base", "piece": base["id"], "node": 1, "strength": ["push"]}]})
        results = column.static_linear()
        found, = results.connection_design
        self.assertEqual((found.id, found.node, found.member), ("base", 1, None))
        assert found.governing and found.state and found.left_out
        self.assertEqual(found.state.source, "push")
        self.assertAlmostEqual(found.state.force[2], -1e5, places=3)
        self.assertAlmostEqual(found.state.moment[1], 2e7, places=1)
        self.assertAlmostEqual(found.left_out[0][0], 5000, places=4)
        self.assertEqual(results.connections.base_plates[0].actions[0].action, found.governing.action)

    def test_a_column_that_warps_says_how_fast_it_twists(self):
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        mode = engine.run(json.loads(
            (path / "buckling-thin-walled.json").read_text())).buckling_modes[1]
        member, = mode.members
        assert member.end_twist_rates is not None
        raw = mode.data["members"][0]
        self.assertEqual(list(member.end_twist_rates), raw["end_twist_rates"])
        self.assertEqual([p.twist_rate for p in member.points],
                         [p["twist_rate"] for p in raw["points"]])
        self.assertGreater(abs(member.end_twist_rates[1]), 1.0)

    def test_semi_rigid_ends(self):
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        document = json.loads((path / "semi-rigid.json").read_text())
        found = engine.run(document).connection_design
        end = found[1].semi_rigid
        assert end is not None and end.source == "down"
        self.assertAlmostEqual(end.moment, 0.4 * 120e3, places=1)
        self.assertLess(end.stiffness, end.initial)
        node = json.loads((path / "semi-rigid-node.json").read_text())
        one, other = (check.semi_rigid for check in engine.run(node).connection_design)
        assert one is not None and one.axial is not None and one.shear_ratio is not None
        assert other is not None and other.shear_ratio is not None
        self.assertAlmostEqual(one.axial, 2.1e11 * 0.0076 * 1e-5 * 5, places=3)
        self.assertAlmostEqual(one.shear_ratio, 1 - other.moment / one.moment, places=8)
        self.assertAlmostEqual(other.shear_ratio, 1 - one.moment / other.moment, places=8)
        beam = engine.Structure(units="kN-m", dim=2)
        beam.material("steel", E=210e6)
        beam.section("s", A=1e-2, I=1e-4)
        beam.node(1, (0, 0))
        beam.node(2, (3, 0))
        beam.member(1, (1, 2), "s", "steel", spring_i={"mz": 9000})
        beam.fixed(1)
        beam.node_load("tip", 2, fy=-10)
        tip = beam.static_linear().case("tip").node(2).uy
        # P L³/3EI + P L²/k
        self.assertAlmostEqual(tip, -(10 * 27 / 3 / 21e3 + 10 * 9 / 9000), places=9)

    def test_masonry_design(self):
        wall = engine.Structure(units="kN-m")
        wall.allow_experimental()
        wall.material("brick", E=4.5e6, G=1.8e6)
        wall.section("wall", A=0.4, Iy=1.6 * 0.25**3 / 12, Iz=0.25 * 1.6**3 / 12, J=7.5e-3)
        wall.node(1, (0, 0, 0))
        wall.node(2, (0, 0, 2.8))
        wall.member(1, (1, 2), "wall", "brick", orientation=(0, 1, 0))
        wall.fixed(1)
        wall.node_load("push", 2, fx=30, fz=-150)
        with self.assertWarns(engine.UnitsWarning):
            wall.masonry_design({
                "masonries": [{"id": "brick", "cohesion": 2e5, "friction": 0.4, "tension": 1.2e5,
                               "crushing": 3.2e6, "factors": {
                                   "sliding": 0.6, "diagonal": 0.7, "toe_crushing": 0.65,
                                   "rocking": 0.9}}],
                "walls": [{"id": "west", "masonry": "brick", "member": 1, "length": 1.6,
                           "thickness": 0.25, "strength": ["push"]}]})
        found, = wall.static_linear().masonry_design.walls
        self.assertEqual((found.wall, found.story, found.out_of_plane), ("west", None, None))
        rocking = next(c for c in found.checks if c.check == "rocking")
        self.assertEqual((rocking.source, rocking.position), ("push", 0))
        self.assertAlmostEqual(rocking.demand, 30 * 2.8, places=6)
        self.assertAlmostEqual(rocking.strength, 0.9 * 150 * 0.8, places=6)
        assert found.governing and found.governing.utilization
        self.assertGreaterEqual(found.governing.utilization, 84 / 108)
        self.assertIsNone(found.confinement)

    def test_masonry_confinement(self):
        def solved(push: float) -> engine.MasonryConfinement:
            wall = engine.Structure(units="kN-m")
            wall.allow_experimental()
            wall.material("brick", E=4.5e6, G=1.8e6)
            wall.section("wall", A=0.4, Iy=1.6 * 0.25**3 / 12, Iz=0.25 * 1.6**3 / 12, J=7.5e-3)
            wall.node(1, (0, 0, 0))
            wall.node(2, (0, 0, 2.8))
            wall.member(1, (1, 2), "wall", "brick", orientation=(0, 1, 0))
            wall.fixed(1)
            wall.node_load("push", 2, fx=push, fz=-150)
            with self.assertWarns(engine.UnitsWarning):
                wall.masonry_design({
                    "masonries": [{"id": "brick", "cohesion": 2e5, "friction": 0.4,
                                   "tension": 1.2e5, "crushing": 3.2e6, "factors": {
                                       "sliding": 0.6, "diagonal": 0.7, "toe_crushing": 0.65,
                                       "rocking": 0.9}}],
                    "walls": [{"id": "west", "masonry": "brick", "member": 1, "length": 1.6,
                               "thickness": 0.25, "strength": ["push"], "confinement": {
                                   "ties": [{"id": "left", "at": -0.7},
                                            {"id": "right", "at": 0.7}]}}]})
            found, = wall.static_linear().masonry_design.walls
            assert found.confinement
            return found.confinement

        # f A / 1.5 · √(1 + σ / f), en kN.
        limit = 120 * 0.4 / 1.5 * math.sqrt(1 + 150 / 0.4 / 120)
        whole = solved(0.99 * limit)
        self.assertEqual((whole.state, whole.ties, whole.panels), ("uncracked", [], []))
        self.assertAlmostEqual(whole.cracking.strength, limit, places=6)
        assert whole.cracking.utilization
        self.assertAlmostEqual(whole.cracking.utilization, 0.99, places=9)
        cracked = solved(80)
        left, right = cracked.ties
        assert left.tension and right.compression
        self.assertEqual((cracked.state, left.tie, right.tension), ("diagonal", "left", None))
        self.assertAlmostEqual(left.tension.force, 80 * 2.8 / 1.4 - 75, places=6)
        self.assertAlmostEqual(right.compression.force, 80 * 2.8 / 1.4 + 75, places=6)
        self.assertAlmostEqual(left.shear.force, 80, places=6)
        self.assertIsNone(left.shear.utilization)
        panel, = cracked.panels
        self.assertEqual(panel.ties, ("left", "right"))
        self.assertAlmostEqual(panel.strut, 80 * math.hypot(1.4, 2.8) / 1.4, places=6)
        self.assertAlmostEqual(panel.beam_tension.force, 80, places=6)
        self.assertAlmostEqual(panel.beam_shear.force, 160, places=6)

    def test_masonry_shared_tie(self):
        """Esquina de dos muros de una barra y su castillo, cada uno con su carga, a mano."""
        corner = engine.Structure(units="kN-m")
        corner.allow_experimental()
        corner.material("brick", E=4.5e6, G=1.8e6)
        corner.section("wall", A=0.6, Iy=0.15**3 * 4 / 12, Iz=0.15 * 4**3 / 12, J=4e-3)
        places = [(2, 0), (0, 1.5), (0, 0)]
        # Local y a lo largo de cada muro.
        for i, ((x, y), up) in enumerate(zip(places, [(0, 1, 0), (-1, 0, 0), (0, 1, 0)]), 1):
            corner.node(2 * i - 1, (x, y, 0))
            corner.node(2 * i, (x, y, 2.8))
            corner.member(i, (2 * i - 1, 2 * i), "wall", "brick", orientation=up)
            corner.fixed(2 * i - 1)
        corner.node_load("push", 2, fx=130, fz=-50)
        corner.node_load("push", 4, fy=110, fz=-35)
        corner.node_load("push", 6, fz=6)
        walls = [
            {"id": name, "masonry": "brick", "member": member, "length": 2 * half + 0.15,
             "thickness": 0.15, "strength": ["push"], "confinement": {
                 "ties": [{"id": "near", "at": -half, "shared": "corner"},
                          {"id": "far", "at": half}]}}
            for name, member, half in (("A", 1, 2.0), ("B", 2, 1.5))]
        with self.assertWarns(engine.UnitsWarning):
            corner.masonry_design({
                "masonries": [{"id": "brick", "cohesion": 2e5, "friction": 0.4,
                               "tension": 1.2e5, "crushing": 3.2e6, "factors": {
                                   "sliding": 0.6, "diagonal": 0.7, "toe_crushing": 0.65,
                                   "rocking": 0.9}}],
                "walls": walls})
        tie, = corner.static_linear().masonry_design.shared_ties
        self.assertEqual((tie.tie, tie.members), ("corner", [3]))
        for end, height in zip(tie.ends, (0, 2.8)):
            for found, hand in zip(end, (0, 0, height)):
                self.assertAlmostEqual(found, hand, places=9)
        self.assertEqual([(w.wall, w.tie, w.state, w.story) for w in tie.walls],
                         [("A", "near", "diagonal", None), ("B", "near", "diagonal", None)])
        assert tie.tension and tie.compression
        # V h / b - P / 2 de cada muro, y la barra, que ninguno lleva en su corte.
        hand = [130 * 2.8 / 4 - 25, 110 * 2.8 / 3 - 17.5]
        for found, own in zip(tie.tension.walls, hand):
            self.assertAlmostEqual(found, own, places=6)
        self.assertAlmostEqual(tie.tension.bars, 6, places=6)
        self.assertAlmostEqual(tie.tension.force, sum(hand) + 6, places=6)
        # Los puntales salen de arriba, donde solo queda la carga.
        self.assertAlmostEqual(tie.compression.force, 25 + 17.5 - 6, places=6)
        self.assertAlmostEqual(tie.compression.position, 1)
        self.assertIsNone(tie.tension.seismic)
        self.assertIsNone(tie.tension.utilization)
        self.assertEqual(tie.cases, [])
        # Con detalle, cada caso: aquí el único es también el mayor.
        with self.assertWarns(engine.UnitsWarning):
            corner.masonry_design({
                "masonries": [{"id": "brick", "cohesion": 2e5, "friction": 0.4,
                               "tension": 1.2e5, "crushing": 3.2e6, "factors": {
                                   "sliding": 0.6, "diagonal": 0.7, "toe_crushing": 0.65,
                                   "rocking": 0.9}}],
                "walls": walls, "shared_ties_detail": True})
        detailed, = corner.static_linear().masonry_design.shared_ties
        case, = detailed.cases
        self.assertEqual((case.source, case.tension, case.compression),
                         ("push", tie.tension, tie.compression))

    def test_load_envelope(self):
        beam = engine.Structure(units="kN-m")
        beam.allow_experimental()
        beam.material("steel", E=210e6, G=80e6)
        beam.section("s", A=1e-2, Iy=1e-4, Iz=1e-4, J=1e-4)
        beam.node(1, (0, 0, 0))
        beam.node(2, (6, 0, 0))
        beam.member(1, (1, 2), "s", "steel")
        beam.fixed(1)
        beam.node_load("down", 2, fz=-10)
        beam.node_load("up", 2, fz=4, fx=3)
        beam.load_envelope("all", ["up", "down"])
        envelope, = beam.static_linear().load_envelopes
        self.assertEqual((envelope.id, envelope.of), ("all", ("up", "down")))
        reactions = envelope.reactions(1)
        self.assertAlmostEqual(reactions.maximum[2].value, 10)
        self.assertEqual(reactions.maximum[2].source, "down")
        self.assertEqual(reactions.minimum[2].source, "up")
        row = reactions.minimum[2].row
        assert row[0] is not None
        self.assertAlmostEqual(row[0], -3)
        peaks = envelope.member(1).extremes
        self.assertAlmostEqual(max(abs(peaks.maximum[4].value), abs(peaks.minimum[4].value)), 60)
        self.assertEqual({peaks.maximum[4].at, peaks.minimum[4].at}, {0.0})
        beam.load_envelope("curve", ["up", "down"], stations=4)
        curve = beam.static_linear().load_envelopes[1].member(1)
        self.assertEqual([place for place, _ in curve.stations], [0, 1 / 3, 2 / 3, 1])

    def geotechnical(self, name: str) -> tuple[engine.Results, engine.Results]:
        """Los resultados de un ejemplo en N y mm, y en SI."""
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        document = json.loads((path / f"{name}.json").read_text())
        s = engine.Structure(units="N-mm")
        s.allow_experimental()
        return s.run(document["analyses"][0]), engine.run(document)

    def test_slopes(self):
        found, si = self.geotechnical("slopes")
        slope, same = found.slopes[0], si.slopes[0]
        self.assertEqual([f.method for f in slope.lowest],
                         ["fellenius", "bishop", "janbu", "spencer", "morgenstern_price"])
        self.assertEqual(slope.solutions[1].factor, same.solutions[1].factor)
        critical = [(a, b) for a, b in zip(found.slopes[1].solutions, si.slopes[1].solutions)
                    if a.kind == "critical"]
        self.assertEqual(len(critical), 2)
        for a, b in critical:
            assert a.radius and b.radius and a.factor
            self.assertAlmostEqual(a.radius / 1e3, b.radius)
            self.assertEqual(a.factor, b.factor)
        hill, bare = found.infinite_slopes[0], si.infinite_slopes[0]
        self.assertAlmostEqual(hill.displacements[0].displacement / 1e3,
                               bare.displacements[0].displacement)

    def test_earth_dam(self):
        found, si = self.geotechnical("earth-dam")
        dam, same = found.slopes[0], si.slopes[0]
        self.assertEqual([(x.state, x.required_factor) for x in dam.states],
                         [("end_of_construction", 1.3), ("steady", 1.5), ("drawdown", 1.2)])
        self.assertEqual(dam.states, same.states)
        self.assertAlmostEqual(dam.states[2].utilization * dam.states[2].factor, 1.2)
        fallen = dam.solutions[-1]
        assert fallen.stages and fallen.factor
        self.assertGreater(fallen.stages.before, fallen.factor)
        self.assertIsNone(dam.solutions[0].stages)

    def test_reinforced_slopes(self):
        found, si = self.geotechnical("reinforced-slopes")
        wall, same = found.slopes[0].solutions[0], si.slopes[0].solutions[0]
        self.assertEqual(wall.factor, same.factor)
        self.assertEqual([p.anchor for p in wall.anchors], [p.anchor for p in same.anchors])
        self.assertAlmostEqual(wall.anchors[0].force * 1e3, same.anchors[0].force, places=4)
        self.assertAlmostEqual(wall.anchors[0].beyond / 1e3, same.anchors[0].beyond)

    def test_liquefaction(self):
        found, si = self.geotechnical("liquefaction")
        self.assertEqual([p.profile for p in found.liquefaction], ["borehole", "sounding"])
        result, same = found.liquefaction[0].results[0], si.liquefaction[0].results[0]
        self.assertEqual([x.state for x in result.layers],
                         ["above_water", "sand", "excluded", "sand", "too_dense"])
        self.assertAlmostEqual(result.settlement / 1e3, same.settlement)
        layer, bare = result.layers[1], same.layers[1]
        assert layer.total_stress and bare.total_stress
        self.assertAlmostEqual(layer.total_stress * 1e6, bare.total_stress, places=4)
        self.assertEqual(layer.factor, bare.factor)

    def test_sheet_walls(self):
        found, si = self.geotechnical("sheet-walls")
        wall, same = found.sheet_walls[0], si.sheet_walls[0]
        a, b = wall.equilibrium[0], same.equilibrium[0]
        assert a.toe and b.toe and a.support_force and b.support_force
        self.assertAlmostEqual(a.toe / 1e3, b.toe)
        self.assertAlmostEqual(a.support_force * 1e3, b.support_force, places=4)
        assert wall.peaks and same.peaks
        self.assertAlmostEqual(wall.peaks.moment, same.peaks.moment, places=3)
        self.assertEqual(set(wall.stages[-1].supports), {"top", "slab"})
        self.assertAlmostEqual(found.anchor_lengths[0].free_length / 1e3,
                               si.anchor_lengths[0].free_length)

    def test_site_response(self):
        found, si = self.geotechnical("site-response")
        a, b = found.site_response[0], si.site_response[0]
        assert a.largest and b.largest
        self.assertEqual(a.largest[0], b.largest[0])
        self.assertAlmostEqual(a.largest[1] / 1e3, b.largest[1])
        self.assertEqual(len(a.records[0].accelerations), 120)
        self.assertAlmostEqual(a.records[0].layers[0].modulus * 1e6,
                               b.records[0].layers[0].modulus, places=1)

    def test_piles(self):
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        document = json.loads((path / "piles.json").read_text())
        s = engine.Structure(units="kN-m")
        s.allow_experimental()
        found = s.run(document["analyses"][0])
        same = engine.run(document)
        self.assertEqual([p.pile for p in found.piles], ["bored", "driven"])
        pile, si = found.piles[0], same.piles[0]
        capacity, plain = pile.capacities[0], si.capacities[0]
        assert capacity.tension and plain.tension and capacity.in_compression
        self.assertAlmostEqual(capacity.tension * 1e3, plain.tension, places=3)
        self.assertEqual(capacity.in_compression.source, "permanent")
        self.assertAlmostEqual(capacity.friction[0][1][0] * 1e3, plain.friction[0][1][0])
        bent, bare = pile.lateral[0], si.lateral[0]
        assert bent.moment and bare.moment and pile.broms
        self.assertAlmostEqual(bent.moment * 1e3, bare.moment, places=3)
        self.assertAlmostEqual(bent.stations[2].ground * 1e3, bare.stations[2].ground, places=3)
        self.assertEqual((bent.failure, pile.broms.failure_mode), (None, "long"))
        group, plain_group = found.pile_groups[0], same.pile_groups[0]
        self.assertEqual([load.failure for load in group.loads], [None] * 3)
        state, plain_state = group.loads[1], plain_group.loads[1]
        self.assertAlmostEqual(state.piles[0].axial * 1e3, plain_state.piles[0].axial, places=3)
        self.assertAlmostEqual(group.ties[0].force * 1e3, plain_group.ties[0].force, places=3)
        used, moment = group.piles[0].compression, group.piles[0].moment
        assert used and used.utilization and moment and moment.distance and group.block
        self.assertLess(used.utilization, 1.0)
        self.assertEqual((group.sections[0].width, group.block.source), (2.8, "gravity"))
        self.assertIsNone(found.pile_groups[1].block)

    def test_solids(self):
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        document = json.loads((path / "solids.json").read_text())
        s = engine.Structure(units="N-mm")
        s.allow_experimental()
        found = s.run(document["analyses"][0]).solids
        same = engine.run(document).solids
        assert found.mesh and same.mesh
        self.assertEqual(len(found.mesh.cells), 3 * 9 + 15)
        self.assertAlmostEqual(found.mesh.nodes[-1][1] / 1e3, same.mesh.nodes[-1][1])
        flow, si = found.seepage[0], same.seepage[0]
        self.assertEqual(set(flow.discharges), {"bed", "face", "tail"})
        self.assertAlmostEqual(flow.discharges["tail"] / 1e9, si.discharges["tail"])
        self.assertAlmostEqual(si.discharges["bed"] + si.discharges["tail"], 0, places=9)
        run = found.heat[0]
        self.assertEqual([s.interval for s in run.states], ["day3", "day30"])
        assert run.largest
        self.assertGreater(run.largest.temperature, 20)
        self.assertEqual([s.reached for s in found.stages], [1, 1, 1])
        stage, plain = found.stages[2], same.stages[2]
        self.assertEqual(set(stage.stresses), {"rock", "concrete"})
        node = next(iter(stage.stresses["concrete"]))
        self.assertAlmostEqual(stage.stresses["concrete"][node][1] * 1e6,
                               plain.stresses["concrete"][node][1], places=3)
        for values, mains in zip(stage.stresses.values(), stage.principal.values()):
            for at, (xx, yy, zz, xy) in values.items():
                largest, middle, least = mains[at]
                self.assertTrue(largest >= middle >= least)
                self.assertAlmostEqual(largest + middle + least, xx + yy + zz)
                half = ((xx - yy) ** 2 / 4 + xy ** 2) ** .5
                self.assertTrue(any(abs(v - (xx + yy) / 2 - half) < 1e-6 for v in mains[at]))
        self.assertAlmostEqual(stage.total_reaction[1], plain.total_reaction[1], places=3)
        self.assertEqual([r[0] for r in stage.reactions], ["base", "left", "right"])
        reduction = found.strength_reductions[0]
        self.assertEqual(reduction.stage, "filling")
        self.assertEqual((reduction.factor, reduction.collapse), (12, None))
        self.assertGreater(max(reduction.plastic_strains), 0)

    def test_trusses_without_structure(self):
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        found = engine.run(json.loads((path / "concrete-sections.json").read_text()))
        gravity, pull = found.concrete_trusses
        self.assertEqual((pull.source, pull.strip, pull.force), ("pull", None, None))
        self.assertAlmostEqual(gravity.bars["top"][0], 200e3, delta=1e-3)
        assert pull.chosen and pull.outside is None
        self.assertEqual(pull.chosen.options, {"main": 1})

    def test_strip_of_a_beam(self):
        s = engine.Structure(units="kN-m")
        s.material("steel", E="200 GPa", G="77 GPa")
        s.section("beam", A="0.01 m2", J="1e-6 m4", Iy="1e-4 m4", Iz="1e-4 m4")
        s.node(1, (0, 0, 0))
        s.node(2, (2, 0, 0))
        s.member(1, (1, 2), section="beam", material="steel")
        s.fixed(1)
        s.node_load("P", 2, fz=-5)
        s.strip("whole", (0, 0, 0), ("200 cm", 0, 0), members=[1], positions=[0, 1])
        case = s.static_linear().case("P")
        (_, first), (_, last) = case.strip("whole").stations
        self.assertAlmostEqual(first[2], -5)
        self.assertAlmostEqual(first[4], 10)
        self.assertAlmostEqual(last[4], 0)

    def test_walls(self):
        """Muro del ejemplo: un registro por piso, con la armadura que ambos necesitan."""
        path = Path(__file__).parents[3] / "crates/engine-api/fixtures/input/valid"
        found = engine.run(json.loads((path / "concrete-walls.json").read_text()))
        low, high = found.concrete_walls
        self.assertEqual((low.group, low.story, low.section), ("wall", "P1", "wall"))
        self.assertEqual(high.story, "P2")
        assert low.strength and low.stirrups and low.gross_compression and low.chosen
        self.assertIn(low.strength.side, ("maximum", "minimum"))
        self.assertEqual(low.chosen, high.chosen)
        self.assertGreater(low.gross_compression.value, 0)
        toward, back = low.sway
        self.assertEqual((toward.toward, back.toward), ((1, 0, 0), (-1, 0, 0)))
        self.assertAlmostEqual(toward.depth, back.depth)
        self.assertAlmostEqual(toward.length, 2)
        self.assertLess(toward.depth, toward.length)


if __name__ == "__main__":
    unittest.main()
