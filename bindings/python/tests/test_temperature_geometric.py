"""buckling.linear y pDelta incluyen la temperatura de la referencia en Kg.

La derivación del factor 200 está en crates/engine-api/tests/temperature_geometric.rs.
"""
import unittest

import mamut_engine as engine


def probe_buckling():
    return {
        "schema": "engine-input/1",
        "units": "SI",
        "options": {"allow_experimental": True},
        "model": {
            "axes": "Z-up",
            "nodes": [
                {"id": 1, "dim": "D2", "coordinates": [0.0, 0.0, 0.0], "dofs": ["Ux", "Uy"]},
                {"id": 2, "dim": "D2", "coordinates": [1.0, 0.0, 0.0], "dofs": ["Ux", "Uy"]},
                {"id": 3, "dim": "D2", "coordinates": [4.0, 0.0, 0.0], "dofs": ["Ux", "Uy"]},
                {"id": 4, "dim": "D2", "coordinates": [1.0, 1.0, 0.0], "dofs": ["Ux", "Uy"]},
            ],
            "members": [
                {"id": 1, "nodes": [1, 2], "section": "s", "law": "elastic", "element": "truss2d.linear"},
                {"id": 2, "nodes": [2, 3], "section": "s", "law": "elastic", "element": "truss2d.linear"},
                {"id": 3, "nodes": [2, 4], "section": "s", "law": "elastic", "element": "truss2d.linear"},
            ],
            "sections": [{"id": "s", "properties": [{"name": "A", "value": 4.0}]}],
            "laws": [{"name": "elastic", "parameters": [
                {"name": "E", "value": 8.0}, {"name": "rho", "value": 0.0},
            ]}],
            "supports": [
                {"id": "a", "node": 1, "restrained": ["Ux", "Uy"]},
                {"id": "c", "node": 3, "restrained": ["Ux", "Uy"]},
                {"id": "d", "node": 4, "restrained": ["Ux", "Uy"]},
            ],
            "masses": [],
        },
        "cases": [{
            "name": "R",
            "loads": [],
            "temperature_loads": [{
                "member": 2, "alpha_per_kelvin": 0.5, "delta_t_kelvin": 0.01,
            }],
        }],
        "combinations": [],
        "analyses": [{
            "method": "buckling.linear",
            "options": {"mode_count": 1, "reference": {"case": "R", "factor": 1.0}},
        }],
    }


def pdelta_gravity():
    return {
        "schema": "engine-input/1",
        "units": "SI",
        "options": {},
        "model": {
            "axes": "Z-up",
            "nodes": [
                {"id": 1, "dim": "D2", "coordinates": [0.0, 0.0, 0.0], "dofs": ["Ux", "Uy"]},
                {"id": 2, "dim": "D2", "coordinates": [2.0, 0.0, 0.0], "dofs": ["Ux", "Uy"]},
            ],
            "members": [{
                "id": 1, "nodes": [1, 2], "section": "s", "law": "elastic",
                "element": "truss2d.linear",
            }],
            "sections": [{"id": "s", "properties": [{"name": "A", "value": 4.0}]}],
            "laws": [{"name": "elastic", "parameters": [
                {"name": "E", "value": 8.0}, {"name": "rho", "value": 0.0},
            ]}],
            "supports": [
                {"id": "a", "node": 1, "restrained": ["Ux", "Uy"]},
                {"id": "b", "node": 2, "restrained": ["Uy"]},
            ],
            "masses": [],
        },
        "cases": [
            {
                "name": "G",
                "loads": [{"node": 2, "values": [{"dof": "Ux", "value": -1.0}]}],
                "temperature_loads": [{
                    "member": 1, "alpha_per_kelvin": 0.5, "delta_t_kelvin": 0.01,
                }],
            },
            {"name": "H", "loads": [{"node": 2, "values": [{"dof": "Uy", "value": 1.0}]}]},
        ],
        "combinations": [],
        "analyses": [{
            "method": "pDelta",
            "options": {
                "gravity": {"case": "G", "factor": 1.0},
                "lateral": {"case": "H", "factor": 1.0},
                "tolerance": 1e-8,
                "max_iterations": 20,
                "displacement_scale": 1.0,
                "rotation_scale": 1.0,
            },
        }],
    }


class TemperatureGeometricTest(unittest.TestCase):
    def test_buckling_reference_includes_the_thermal_axial(self):
        factor = engine.run(probe_buckling()).data["buckling"]["modes"][0]["eigenvalue"]
        self.assertAlmostEqual(factor, 200.0, delta=1e-9)

    def test_pdelta_gravity_accepts_temperature(self):
        self.assertIn(engine.run(pdelta_gravity()).status, ("ok", "warning"))
