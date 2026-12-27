"""Partes del motor usadas sin crear un modelo, contra soluciones cerradas."""
from copy import deepcopy
import dataclasses
import importlib
import json
import math
from pathlib import Path
import re
import typing
import unittest
import warnings

import mamut_engine as engine
from mamut_engine import (
    _areas, elements, linalg, materials, member, sections, shear, slabs, soils, struts, units,
)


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

    def test_section_strength_in_consistent_units(self):
        def column(newton, meter):
            size = {"width": 0.4 * meter, "height": 0.5 * meter}
            pascal = newton / meter**2
            bars = sections.rectangle_bars(**size, cover=0.05 * meter, along_width=2,
                                           along_height=3, area=6e-4 * meter**2)
            section = sections.Section(
                sections.rectangle(**size),
                sections.concrete_block(stress=25e6 * pascal, depth_ratio=0.8),
            ).with_bars(bars, sections.steel(E=200e9 * pascal, fy=400e6 * pascal))
            return section.strength(crushing=0.003, compression_cap=0.75,
                                    factors=[(0.002, 0.6), (0.006, 0.95)])

        area = 6 * 6e-4
        squash = 25e6 * (0.2 - area) + 400e6 * area
        self.close(column(1, 1).pure_compression, -0.75 * 0.6 * squash)
        self.close(column(1, 1).pure_tension, 0.95 * 400e6 * area)
        demand = (-9e5, 5e4, -1.2e5)
        in_si = column(1, 1).utilization(demand)
        in_kn_mm = column(1e-3, 1e3).utilization((-9e2, 5e4, -1.2e5))
        self.close(in_kn_mm, in_si)
        point = column(1, 1).strength_along(demand)
        for strength, value in zip(point.force, demand):
            self.close(strength * in_si, value)
        fixed = column(1, 1).moment_strength(point.force[0], point.force[1:])
        self.close(fixed.force[2], point.force[2], 1e-6)
        self.assertEqual(column(1, 1).utilizations([(0, 0, 0), demand]), [0.0, in_si])
        hollow = sections.circle(0.8).with_hole([(-0.1, -0.1), (0.1, -0.1), (0, 0.2)])
        self.close(hollow.properties.area, math.pi * 0.16 - 0.03, 1e-12)
        with self.assertRaises(engine.InvalidInputError):
            sections.polygon([(0, 0), (1, 1), (1, 0), (0, 1)])

    def test_section_axes_are_those_of_the_analysis(self):
        """Una viga con la armadura en la cara traccionada resiste mucho más que al revés."""
        s = engine.Structure(dim=3)
        s.node(1, (0, 0, 0))
        s.node(2, (3, 0, 0))
        s.material("concrete", E=25e9, G=10e9)
        s.section("beam", A=0.12, J=1e-3, Iy=1e-3, Iz=1e-3)
        s.member(1, (1, 2), "beam", "concrete")
        s.fixed(1)
        # El voladizo baja en +y y en +z: se tracciona la cara opuesta a la carga.
        s.node_load("y", 2, fy=-3e4)
        s.node_load("z", 2, fz=-3e4)
        results = s.static_linear()
        shape = sections.rectangle(width=0.3, height=0.3)

        def ratio(case, y, z):
            bars = [sections.Bar(1e-3, y, z), sections.Bar(1e-6, -y, -z)]
            section = sections.Section(
                shape, sections.concrete_block(stress=25e6, depth_ratio=0.8),
            ).with_bars(bars, sections.steel(E=200e9, fy=400e6))
            _, (n, _, _, _, my, mz) = results.case(case).member(1).stations[0]
            return section.strength(crushing=0.003).utilization((n, my, mz))

        for case, (y, z) in {"y": (0.1, 0), "z": (0, 0.1)}.items():
            self.assertLess(ratio(case, y, z), 1.2)
            self.assertGreater(ratio(case, -y, -z), 5)

    def test_section_of_several_materials(self):
        """Compresión y tracción puras: cada material aporta su tensión en su área."""
        section = sections.Section(
            sections.rectangle(width=0.4, height=0.6),
            sections.concrete_parabola(strength=20e6, peak_strain=0.002),
        ).with_region(sections.rectangle(width=0.3, height=0.4),
                      sections.concrete_parabola(strength=30e6, peak_strain=0.002))
        # Dos barras en el hormigón exterior y una en el interior, de otro acero.
        section = section.with_bars(
            [sections.Bar(1e-3, 0.25, 0), sections.Bar(1e-3, -0.25, 0)],
            sections.steel(E=200e9, fy=400e6),
        ).with_bars([sections.Bar(2e-3, 0, 0)], sections.steel(E=200e9, fy=500e6))
        strength = section.strength(crushing=0.0035)
        self.close(strength.pure_tension, 2e-3 * 400e6 + 2e-3 * 500e6)
        self.close(strength.pure_compression,
                   -(20e6 * (0.24 - 0.12 - 2e-3) + 30e6 * (0.12 - 2e-3) + 1.8e6))
        self.assertEqual([bar.y for bar in section.bars], [0.25, -0.25, 0])
        self.close(section.shape.properties.area, 0.24)
        with self.assertRaises(engine.InvalidInputError):
            section.with_region(sections.circle(0.2), sections.concrete_linear(30e9))

    def test_cracked_section_and_crack_width(self):
        """Viga con una capa de armadura: la fibra neutra sale de b x²/2 = n As (d − x)."""
        b, d, area, ratio, moment = 0.3, 0.5, 1.5e-3, 7.0, 1e5
        section = sections.Section(
            sections.rectangle(width=b, height=0.56), sections.concrete_linear(200e9 / ratio),
        ).with_bars([sections.Bar(area, 0.28 - d, 0)], sections.steel_linear(200e9))
        state = section.service_state((0, 0, moment))
        x = ratio * area / b * (math.sqrt(1 + 2 * b * d / (ratio * area)) - 1)
        inertia = b * x**3 / 3 + ratio * area * (d - x) ** 2
        self.close(state.concrete_stress[0], moment * x / inertia, 1e-8)
        (strain, stress), = state.bars
        self.close(stress, ratio * moment * (d - x) / inertia, 1e-8)
        self.close(state.stiffness, 200e9 / ratio * inertia, 1e-8)
        width = state.crack_width(spacing=0.2, stiffening=1e-4)
        self.close(width.bar, 0.2 * (strain - 1e-4))
        self.close(width.face, 0.2 * (strain * (0.56 - x) / (d - x) - 1e-4), 1e-8)
        bond = sections.Bond(depth=0.1, cover_factor=2, bond_factor=0.25, tensile_strength=2e6,
                             modular_ratio=ratio, mean_tension=0.5)
        cracks = section.cracks(state, bond)
        assert cracks is not None
        diameter = math.sqrt(4 * area / math.pi)
        self.close(cracks.ratio, area / (b * 0.1))
        self.close(cracks.spacing, 2 * (0.06 - diameter / 2) + 0.25 * diameter / cracks.ratio)
        mean = 0.5 * 2e6 * (b * 0.1 + ratio * area) / (area * 200e9)
        self.close(cracks.width.bar, cracks.spacing * (strain - mean))
        self.assertIsNone(section.cracks(section.service_state((-1e6, 0, 0)), bond))

    def test_confined_core_and_mean_strains(self):
        """Ejemplo de Mander, Priestley y Park: 30 MPa con 2,7 y 5,1 MPa da 49,5 MPa."""
        plain = {"strength": 30e6, "peak_strain": 0.002, "E": 27e9}
        # Sin arcos entre cercos ni entre barras, la presión es fuerza entre superficie.
        hoops = sections.rectangular_hoops(
            width=0.3, height=0.5, area_along_width=5.1e6 * 0.05 / 420e6,
            area_along_height=2.7e6 * 0.03 / 420e6, gaps=[1e-6], spacing=0.1,
            clear_spacing=0, fy=420e6, longitudinal_area=1e-9)
        self.close(hoops.pressures[0], 2.7e6, 1e-6)
        self.close(hoops.pressures[1], 5.1e6, 1e-6)
        strength = sections.confined_strength(**plain, hoops=hoops)
        self.close(strength, 49.5e6, 3e-3)
        spiral, rings = (sections.round_hoops(
            diameter=0.4, area=79e-6, spacing=0.1, clear_spacing=0.09, fy=420e6,
            longitudinal_area=1e-9, spiral=kind).pressures[0] for kind in (True, False))
        self.close(rings / spiral, 1 - 0.09 / 0.8, 1e-6)
        column = sections.Section(
            sections.rectangle(width=0.4, height=0.6),
            sections.concrete_cover(**plain, spalling_strain=0.005),
        ).with_region(sections.rectangle(width=0.3, height=0.5), sections.concrete_confined(
            **plain, hoops=hoops, last_strain=0.03)
        ).with_bars([sections.Bar(1e-9, 0, 0)], sections.steel(E=200e9, fy=420e6))
        peak = 0.002 * (1 + 5 * (strength / 30e6 - 1))
        self.close(column.strength(crushing=peak).pure_compression, -0.15 * strength, 1e-5)
        # Sin fisuras, la curvatura es M / EI; muy fisurada y sin ayuda, la de la fisura.
        beam = sections.Section(
            sections.rectangle(width=0.3, height=0.6), sections.concrete_linear(25e9),
        ).with_bars([sections.Bar(1.5e-3, -0.24, 0)], sections.steel_linear(25e9))
        whole = beam.mean_state((0, 0, 1e4), sections.Stiffening(2.5e6, 1))
        self.close(whole.strains[2], 1e4 / (25e9 * 5.4e-3), 1e-8)
        self.assertEqual(whole.cracked, 0)
        mean = beam.mean_state((0, 0, 2e5), sections.Stiffening(2.5e6, 0))
        self.close(mean.strains[2], beam.service_state((0, 0, 2e5)).strains[2], 1e-8)

    def test_whole_member(self):
        """Flecha 5 q L⁴ / 384 EI y columna con momento constante, M / cos(k L / 2)."""
        # κ = q x (L − x) / 2 EI, con q / EI = 1 y L = 6.
        curve = [member.Piece(0, 3, (0, 3.375, 4.5)), member.Piece(3, 6, (4.5, 3.375, 0))]
        self.close(member.deflections(curve)[1], -5 * 6**4 / 384)
        self.close(member.deflections([member.Piece(0, 2, (1, 1, 1))], "start")[-1], 2)
        column = member.Slender(length=4, stiffness=2e7, compression=3e6, bow=0.01)
        halves = [member.Piece(0, 2, (1e4,) * 3), member.Piece(2, 4, (1e4,) * 3)]
        k = math.sqrt(3e6 / 2e7)
        self.close(1e4 + column.moments(halves)[0].end, 1e4 / math.cos(2 * k), 1e-7)
        self.close(column.buckling_load, math.pi**2 * 2e7 / 16)
        self.close(column.bow_moment(2), 3e4 / (1 - 3e6 / column.buckling_load))
        with self.assertRaises(engine.AnalysisError):
            member.Slender(4, 2e7, 2e7).moments(halves)

    def test_struts_and_ties(self):
        """Muro con dos diagonales: 0,8 · (48 / 0,6 + 50), y la gravedad alivia el tirante."""
        wall = struts.Truss(
            nodes={"a": (0, 0), "b": (4, 0), "c": (0, 3), "d": (4, 3)},
            bars={
                "edge": struts.tie("a", "c", 48), "post": struts.strut("b", "d", 1000),
                "beam": struts.strut("c", "d", 1000), "strut": struts.strut("b", "c", 100),
                "diagonal": struts.tie("d", "a", 50),
            },
            supports={"a": (True, True), "b": (True, True)},
        )
        found = wall.strength({"c": (1, 0)})
        self.close(found.factor, 104)
        self.close(found.forces["strut"], -80)
        self.close(found.reactions["b"][1], 78)
        self.close(wall.strength({"c": (1, 0)}, fixed={"c": (0, -6)}).factor, 112)
        self.assertIsNone(wall.strength({"c": (1, 0)}, fixed={"c": (0, 60)}))
        with self.assertRaises(ValueError):
            wall.strength({"e": (1, 0)})
        # Biela de 3 por 3,6 m: manda la cara del nudo, de 0,2 por 0,4 m.
        zone = struts.Zone((0.4, 0.4), 8e6)
        low = struts.Truss(
            nodes={"a": (0, -1.8), "b": (0, 1.8), "c": (3, -1.8)},
            bars={"edge": struts.tie("a", "c", 1e9), "strut": struts.strut("b", "c")},
            supports={"a": (True, True), "b": (True, True)},
            concrete=struts.Concrete(0.2, 50e6, (-2, 2), {n: zone for n in "abc"}),
        )
        found = low.strength({"c": (0, 1)})
        self.close(found.factor, 640e3)
        self.close(found.faces["c"], 1)
        drawn = struts.grid([3], faces=(-2, 2), node=(0.4, 0.4), thickness=0.2,
                            strut_stress=50e6, node_stress=8e6, edge=1e9, floor=1e9)
        self.assertEqual(drawn.nodes["node1.1"], (3, 1.8))
        self.close(drawn.strength({"node0.1": (0, 1)}).factor, 640e3)
        with self.assertRaises(ValueError):
            struts.Truss(low.nodes, low.bars, low.supports).strength({"c": (0, 1)})
        self.close(struts.strut_width(bearing=0.4, tie_height=0.2, angle=math.pi / 6),
                   0.2 + 0.1 * math.sqrt(3))

    def test_slab_bars(self):
        """Losa en voladizo, con los ejes de las láminas girados y sin girar."""
        needed = slabs.Mesh().required(10, -8, 3)
        self.assertEqual(needed, slabs.FaceMoments((11.125, 0), (0, 8.9)))
        self.close(slabs.Mesh().utilization(10, -8, 3, needed), 1)
        self.assertIsNone(slabs.Mesh().utilization(0, 0, 1, slabs.FaceMoments((9, 9), (0, 0))))

        def shell(turn):
            s = engine.Structure()
            s.material("c", E=25e9, G=10e9)
            for i in range(3):
                for j in range(3):
                    s.node(1 + i + 3 * j, (i, j, 0))
            axis = (math.cos(turn), math.sin(turn), 0)
            for n, first in enumerate((1, 2, 4, 5)):
                s.shell(11 + n, (first, first + 1, first + 4, first + 3), 0.2, "c", axis=axis)
            for node in (1, 4, 7):
                s.fixed(node)
            s.node_load("P", 9, fz=-10e3)
            return s.static_linear().case("P").shell(12).points[0][3:6]

        # Barras a 0,3 y 1,5 rad de X, vistas desde los dos ejes.
        straight = slabs.Mesh((0.3, 1.5)).required(*shell(0))
        turned = slabs.Mesh((0.3 - math.pi / 6, 1.5 - math.pi / 6)).required(*shell(math.pi / 6))
        self.assertGreater(max(straight.negative), 500)
        for a, b in zip(straight.positive + straight.negative,
                        turned.positive + turned.negative):
            self.assertAlmostEqual(a, b, delta=1e-6)

    def test_shear_and_torsion(self):
        """Celosía con cot 2: una fisura sobre un brazo de 0,5 m mide 1 m y cruza 10 estribos."""
        struts = shear.Struts(stress=10e6, cot=2.0)
        web = shear.Web(width=0.25, lever_arm=0.5, concrete=50e3, struts=struts)
        stirrups = shear.Stirrups(area=200e-6, legs=4, spacing=0.1, strength=400e6)
        strength = web.strength(stirrups)
        self.close(strength.steel, 10 * 200e-6 * 400e6)
        self.close(strength.total, 10e6 * 0.25 * 0.5 * 0.4)
        self.close(web.required_stirrups(450e3, strength=400e6), 1e-3)
        self.assertIsNone(web.required_stirrups(501e3, strength=400e6))
        tube = shear.tube_inside(sections.rectangle(width=0.4, height=0.6), 0.1)
        self.close(tube.area, 0.15)
        resisted = tube.strength(struts, stirrups, longitudinal=1.2e-3,
                                 longitudinal_strength=500e6)
        self.close(resisted.total, 0.3 * 1.2e-3 * 500e6 / 3.2)
        self.close(tube.cracking(2e6), 0.3 * 0.1 * 2e6)
        both = shear.combined(web, stirrups, shear=250e3, torsion=(tube, 3e4))
        self.close(both.stirrups, 200e3 / strength.steel + 3e4 / resisted.stirrups)
        alone = shear.combined(web, stirrups, shear=250e3)
        self.close(alone.struts, 0.5)
        # 1 + cot² = σ b / (A f / s): 3.125, y dentro de los límites.
        self.close(web.strongest(stirrups, (0.5, 1.0)).struts.cot, 1.0)
        bare = shear.Web(width=0.25, lever_arm=0.5, concrete=0, struts=struts)
        self.close(bare.strongest(stirrups, (1, 2.5)).struts.cot, math.sqrt(3.125 - 1), 1e-9)
        # Sección circular: girar el cortante no cambia nada.
        sides = [shear.Side(web, stirrups, 250e3 * part) for part in (0.6, 0.8)]
        turned = shear.combined_both(*sides, exponent=2, torsion=(tube, 3e4))
        self.close(turned.stirrups, both.stirrups)
        self.close(turned.struts, both.struts)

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
        told = soils.Layer(5, soils.Datum(18, "correlated"), soils.Datum(20, "range"))
        named = soils.vertical_stress([told], [5], water_depth=soils.Datum(1, "measured"))[0]
        self.close(named.effective, point.effective)
        self.assertEqual((named.assumed, named.correlated, named.range), (
            ("water_unit_weight_kn_m3",), ("layers[0].gamma_kn_m3",),
            ("layers[0].gamma_sat_kn_m3",)))
        height, mv, k = 4.0, 5e-4, 1e-9
        time = 0.2 * (height / 2)**2 / (k / (mv * 9.81))
        middle, last = soils.consolidation([soils.ClayLayer(height, mv=mv, k=k, elements=40)],
                                           100, [time, 40 * time])
        degree = 1 - sum(8 / ((2 * i + 1) * math.pi)**2
                         * math.exp(-((2 * i + 1) * math.pi / 2)**2 * 0.2) for i in range(50))
        self.close(middle.degree, degree, 0.01)
        self.close(last.settlement, mv * 100 * height, 1e-6)
        # Con cv y mv, sin k: el mismo estrato.
        cv = k / (mv * 9.81)
        again, _ = soils.consolidation([soils.ClayLayer(height, mv=mv, cv=cv, elements=40)],
                                       100, [time, 40 * time])
        self.close(again.settlement, middle.settlement, 1e-9)
        named = soils.consolidation([soils.ClayLayer(height, soils.Datum(mv, "correlated"), k)],
                                    soils.Datum(100, "measured"), [time])
        self.assertEqual((named.correlated, named.range), (("layers[0].mv_per_kpa",), ()))
        # FHWA/RD-86/168, apéndice C: 689 días para el 89 %, con drenes de 0.16 ft y 9.5 ft.
        ft, day = 0.3048, 86400.0
        cv = 0.1 * ft**2 / day
        clay = soils.ClayLayer(60 * ft, mv=1e-3, cv=cv, kh=cv * 1e-3 * 9.81, elements=60,
                               secondary_ratio=0.01)
        found = soils.consolidation(
            [clay], 0, [730 * day, 7300 * day], max_step=day,
            drains=soils.Drains(60 * ft, influence=9.5 * ft, diameter=0.16 * ft),
            lifts=[soils.Lift(100, (0, 0))], goals=[{"degree": 0.89}], secondary=(0, 0.89))
        assert found.goals[0] is not None and found.primary_end == found.goals[0]
        self.close(found.goals[0] / day, 689, 0.005)
        self.close(found[1].secondary, 0.6 * ft * math.log10(7300 * day / found.goals[0]), 1e-9)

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


REPOSITORY = Path(__file__).parents[3]


def leaves(value, path=""):
    """Los valores de una vista, por su ruta."""
    if value is None or isinstance(value, (str, bool, int, float)):
        yield path, value
    elif isinstance(value, dict):
        for key, item in value.items():
            yield from leaves(item, f"{path}[{key}]")
    elif isinstance(value, (list, tuple)):
        for i, item in enumerate(value):
            yield from leaves(item, f"{path}[{i}]")
    else:
        names = ([f.name for f in dataclasses.fields(value)] if dataclasses.is_dataclass(value)
                 else [n for n in dir(type(value)) if isinstance(getattr(type(value), n), property)])
        for name in names:
            yield from leaves(getattr(value, name), f"{path}.{name}")


class AreasTest(unittest.TestCase):
    """Un método sin estructura desde su módulo, sin escribir el documento."""

    VIEWS = {
        "retainingWalls": ["retaining_walls", "propped_walls"], "connections": ["connections"],
        "cableNetwork": ["cable_networks"], "powerLines": ["power_lines"],
        "tanks": ["tank_walls", "tank_cells", "tank_flotation", "tank_liquids", "elevated_tanks"],
        "compositeBeams": ["composite_beams"],
        "silos": ["silos"], "gravityDams": ["gravity_dams"], "masonry": ["masonry"],
        "steelMembers": ["steel_profiles", "steel_members"],
        "slopes": ["slopes", "infinite_slopes"], "liquefaction": ["liquefaction"],
        "sheetWalls": ["sheet_walls", "excavation_bottoms", "excavation_piping", "anchor_lengths"],
        "siteResponse": ["site_response"], "recordSpectrum": ["record_spectra"],
        "soilTests": ["soil_tests"],
        "groundImprovement": ["stone_columns", "rigid_inclusions"],
        "soilStructure": ["soil_structure"],
        "piles": ["piles", "pile_groups"],
        "concreteSections": ["concrete_sections", "concrete_trusses"], "solids": ["solids"],
        "footings": ["footings", "concrete_footings", "concrete_straps"]}

    def examples(self):
        found = {}
        for path in (REPOSITORY / "crates/engine-api/fixtures/input/valid").glob("*.json"):
            document = json.loads(path.read_text())
            if document["analyses"][0]["method"] in _areas.MODULES:
                found[document["analyses"][0]["method"]] = document
        self.assertEqual(set(found), set(_areas.MODULES))
        self.assertEqual(set(found), set(self.VIEWS))
        return found

    def values(self, results, method):
        return dict(leaf for name in self.VIEWS[method]
                    for leaf in leaves(getattr(results, name), name))

    def test_every_area_and_its_units(self):
        """Los mismos números en otro sistema coherente dan los mismos números.

        Es la homogeneidad dimensional: falla si una entrada o una vista tiene mal su unidad."""
        for method, document in self.examples().items():
            options = document["analyses"][0]["options"]
            run = importlib.import_module(f"mamut_engine.{_areas.MODULES[method]}").run
            with self.subTest(method=method):
                si = run(**options)
                self.assertEqual(si.to_dict(), engine.run(document).to_dict())
                if method == "liquefaction":
                    continue  # Sus correlaciones llevan dentro la presión atmosférica.
                for liquid in options.get("liquids", []):
                    liquid.setdefault("gravity", 9.80665)
                if method == "soilTests":
                    # Las correlaciones llevan dentro sus unidades; los ensayos de laboratorio no.
                    options = {"water_unit_weight": 9810, **{
                        kind: options[kind] for kind in ("samples", "oedometers", "shear_strengths")}}
                    for sample in options["samples"]:
                        sample.pop("correlations", None)
                heat = {}
                if method == "solids":
                    options["mesh"]["thickness"] = 1
                    # El calor sigue en W y m. Un cuerpo 1000 veces menor tiene las mismas
                    # temperaturas si k/L² y h/L no cambian.
                    heat = deepcopy(options["heat"])
                    for material in heat["materials"]:
                        material["conductivity"] *= 1e-6
                    for exchange in heat["runs"][0]["exchanges"]:
                        exchange["coefficient"] *= 1e-3
                    heat = {"heat": heat}
                expected = self.values(run(**options), method)
                found = self.values(run(**{**options, **heat}, units="N-mm"), method)
                largest = {}
                for path, value in expected.items():
                    if isinstance(value, float):
                        field = re.sub(r"\[[^]]*]", "", path)
                        largest[field] = max(largest.get(field, 0), abs(value))
                compared = 0
                for path, value in expected.items():
                    # piles[1] va por el SPT, que da pascales a partir de golpes. Un redondeo puede
                    # dar un tramo menos a una malla: se compara con holgura. También elige entre
                    # dos esquinas con la misma presión.
                    if (isinstance(value, float) and isinstance(found.get(path), float)
                            and not path.startswith("piles[1]") and ".stations[" not in path
                            and not (method == "footings" and ".point[" in path)
                            and (".points[" not in path or method == "recordSpectrum")):
                        scale = largest[re.sub(r"\[[^]]*]", "", path)]
                        self.assertLessEqual(abs(found[path] - value), 0.03 * scale + 1e-6, path)
                        compared += 1
                self.assertGreater(compared, 10)

    def test_values_by_hand_in_other_units(self):
        from mamut_engine import liquefaction, piles, tanks
        pile = {"id": "P", "soil": "clay", "length": 12, "width": 0.4, "perimeter": 1.6,
                "toe_area": 0.16, "loads": [{"id": "dead", "axial": 300}],
                "capacities": [{"id": "a", "shaft": ["alpha"], "toe": "alpha"}]}
        soil = {"id": "clay", "layers": [
            {"thickness": 20, "unit_weight": 18, "undrained_strength": [40, 80],
             "alpha": {"adhesion": 0.6, "bearing_factor": 9}}]}
        found = piles.run(piles=[pile], soils=[soil], units="kN-m").piles[0].capacities[0]
        self.assertAlmostEqual(found.compression, 0.6 * 52 * 1.6 * 12 + 9 * 64 * 0.16)
        self.assertAlmostEqual(found.in_compression.demand, 300)
        # EI = 60 MN·m², 5 m fuera del terreno y 12 m dentro, con 20 MN/m²; ENG-GEO-028.
        pile = {**pile, "head_depth": -5, "length": 17, "modulus": 30e6, "inertia": 0.002,
                "area": 0.16, "buckling": {"ground_displacement": 0.01}}
        soil["layers"][0]["p_y"] = {"kind": "points", "points": [[0, 0, 0], [0.1, 2000, 2000]]}
        found = piles.run(piles=[pile], soils=[soil], units="kN-m").piles[0].buckling
        self.assertLess(abs(found.critical_load / 3131.6747 - 1), 1e-4)
        self.assertAlmostEqual(found.ratios["dead"], 300 / found.critical_load)
        uplift, = tanks.run(units="kip-in", flotation=[{
            "id": "t", "area": 1000, "water_unit_weight": 62.4 / 1000 / 12**3,
            "states": [{"id": "s", "weight": 5, "head": 100}]}]).tank_flotation
        self.assertAlmostEqual(uplift.uplift.demand, 62.4 / 1000 / 12**3 * 1000 * 100)

        def factor(stress, system):
            return liquefaction.run(
                units=system, earthquakes=[{"id": "e", "acceleration": 0.3, "magnitude": 7}],
                profiles=[{"id": "p", "correlations": ["youd_spt"], "overburden_exponent": 0.7,
                           "layers": [{"id": "sand", "top": 3, "bottom": 5, "blows": 12,
                                       "total_stress": 72 * stress, "effective_stress": 47 * stress}],
                           }]).liquefaction[0].results[0].layers[0].factor
        self.close(factor(1, "kN-m"), factor(1000, "SI"))

    def close(self, actual, expected):
        self.assertLessEqual(abs(actual - expected), 1e-9 * abs(expected))

    def test_mistakes(self):
        from mamut_engine import piles
        for call, text in (
                (lambda: piles.run(piles=[{"id": "P", "soil": "s", "wide": 1}]), "piles[0]"),
                (lambda: piles.run(units="kN"), "kN-m"),
                (lambda: piles.run(units="kN-m", piles=[{"id": "P", "soil": "x", "length": 12,
                                                         "width": 0.4, "perimeter": 1.6,
                                                         "toe_area": 0.16, "loads": []}]),
                 "pile P: soil x")):
            with self.assertRaises(engine.InvalidInputError) as caught:
                call()
            self.assertIn(text, str(caught.exception))
        options = self.examples()["silos"]["analyses"][0]
        s = engine.Structure(units="kN-m")
        s.allow_experimental()
        with self.assertWarns(engine.UnitsWarning) as warned:
            s.run(options)
        self.assertIn("mamut_engine.silos.run", str(warned.warning))
        self.assertEqual(warned.filename, __file__)
        with warnings.catch_warnings():
            warnings.simplefilter("error")
            s = engine.Structure()
            s.allow_experimental()
            s.run(options)

    def test_structure_says_what_it_reads_in_si(self):
        calls = {
            "concrete_design": lambda s: s.concrete_design({"concretes": [], "steels": []}),
            "steel_design": lambda s: s.steel_design({"members": []}),
            "connection_design": lambda s: s.connection_design({"pieces": {}, "checks": []}),
            "masonry_design": lambda s: s.masonry_design({"masonries": []}),
            "foundations": lambda s: s.foundations({"footings": []}),
            "raft": lambda s: self.assertRaises(engine.InvalidInputError, s.run,
                                                {"method": "raft", "options": {}}),
            **{method: lambda s, method=method: self.assertRaises(
                engine.InvalidInputError, s.run, {"method": method, "options": {}})
               for method in ("responseSpectrum", "pushover", "movingLoads", "consolidation1d")}}
        for name, call in calls.items():
            with self.subTest(name=name):
                with self.assertWarns(engine.UnitsWarning) as warned:
                    call(engine.Structure(units="kN-m"))
                self.assertIn(f"{name} lee aquí sus números en SI", str(warned.warning))
                with warnings.catch_warnings():
                    warnings.simplefilter("error")
                    call(engine.Structure())
        with warnings.catch_warnings():
            warnings.simplefilter("error")  # Structure.raft sí convierte lo que recibe.
            self.assertRaises(engine.InvalidInputError,
                              engine.Structure(units="kN-m").raft, [1], [(1, 1e4, 0.3, 18)])

    def test_mass_of_a_section_by_its_matrices_goes_in_the_units_of_the_structure(self):
        plane = [[1, 0, 0], [0, 1, 0], [0, 0, 1]]
        for units, mass in (("SI", 480), ("kN-m", 0.48), ("N-mm", 480e-9)):
            s = engine.Structure(units=units)
            s.stiffness_section("slab", thickness=0.2, membrane=plane, bending=plane,
                                shear=[[1, 0], [0, 1]], mass_per_area=mass)
            section = s.model({"method": "linearStatic"}).to_dict()["model"]["shell_sections"][0]
            self.assertAlmostEqual(section["stiffness"]["mass_per_area"], 480)

    def test_examples_of_the_guide(self):
        guide = (REPOSITORY / "bindings/python/docs/GUIA_USUARIO.md").read_text()
        section = guide.split("## Áreas sin estructura")[1].split("\n## ")[0]
        blocks = re.findall(r"```python\n(.*?)```", section, re.S)
        self.assertEqual(len(blocks), len(_areas.MODULES))
        for block in blocks:
            with self.subTest(block=block[:60]):
                exec(block, {"print": lambda *values: self.assertNotIn(None, values)})


if __name__ == "__main__":
    unittest.main()
