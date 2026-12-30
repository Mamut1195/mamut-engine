"""Checks installed stubs and DTO against Rust contracts offline.

Complements get_type_hints when mypy/pyright is unavailable. Checks exports,
PyO3 signatures, and required/optional fields; does not replace a full checker.
"""
import ast
import inspect
from pathlib import Path
import typing
import unittest

import mamut_engine as engine
from mamut_engine import _native, types


class TypingContractTest(unittest.TestCase):
    def test_every_public_import_is_exported_and_typed(self):
        source = ast.parse((Path(engine.__file__).parent / "__init__.py").read_text())
        names = {alias.asname for node in source.body if isinstance(node, ast.ImportFrom)
                 for alias in node.names if alias.asname == alias.name}
        # «X as X» es lo que un comprobador de tipos trata como público.
        self.assertEqual(names | {"__version__"}, set(engine.__all__))
        self.assertEqual(len(engine.__all__), len(set(engine.__all__)))
        self.assertIsInstance(engine.__version__, str)

    def test_native_stub_matches_actual_function_signatures(self):
        stub = ast.parse((Path(engine.__file__).parent / "_native.pyi").read_text())
        functions = {n.name: n for n in stub.body if isinstance(n, ast.FunctionDef)}
        classes = {n.name: n for n in stub.body if isinstance(n, ast.ClassDef)}
        expected = {name for name in vars(_native) if not name.startswith("_")}
        self.assertEqual(set(functions) | set(classes), expected)
        for name, node in functions.items():
            with self.subTest(function=name):
                signature = inspect.signature(getattr(_native, name))
                self.assertEqual(list(signature.parameters),
                                 [p.arg for p in node.args.args])
                self.assertFalse(node.args.posonlyargs or node.args.kwonlyargs)
                self.assertTrue(all(p.kind == inspect.Parameter.POSITIONAL_OR_KEYWORD
                                    for p in signature.parameters.values()))
                self.assertTrue(all(p.annotation is not None for p in node.args.args))
                self.assertIsNotNone(node.returns)
                defaults = [p.default for p in signature.parameters.values()
                            if p.default is not inspect.Parameter.empty]
                self.assertEqual(defaults, [ast.literal_eval(d) for d in node.args.defaults])
        for name in classes:
            self.assertTrue(inspect.isclass(getattr(_native, name)))
        for name in ("EngineError", "InvalidInputError", "CancelledError",
                     "AnalysisError", "InternalEngineError"):
            self.assertTrue(issubclass(getattr(_native, name), Exception))

    def assert_fields(self, dto, schema):
        self.assertEqual(set(typing.get_type_hints(dto)), set(schema["properties"]), dto)
        self.assertEqual(dto.__required_keys__, set(schema.get("required", [])), dto)
        self.assertEqual(dto.__optional_keys__,
                         set(schema["properties"]) - set(schema.get("required", [])), dto)

    def test_typed_documents_follow_required_and_optional_schema_fields(self):
        for name, prefix, root in (("engine-input/1", "Input", types.ModelDocument),
                                   ("results/1", "Result", types.ResultsDocument)):
            spec = engine.schema(name)
            self.assert_fields(root, spec)
            for key, definition in spec["$defs"].items():
                if "properties" in definition:
                    with self.subTest(schema=name, definition=key):
                        self.assert_fields(getattr(types, prefix + key[0].upper() + key[1:]),
                                           definition)
        input_spec = engine.schema("engine-input/1")
        self.assert_fields(types.InputOptions, input_spec["properties"]["options"])
        analysis_branches = input_spec["$defs"]["analysis"]["oneOf"]
        analysis_dtos = (types.LinearStaticAnalysis, types.PDeltaAnalysis,
                         types.PDeltaCombinationsAnalysis,
                         types.ModalAnalysis, types.SpectrumAnalysis,
                         types.NonlinearStaticAnalysis, types.SoilProfileAnalysis,
                         types.Consolidation1dAnalysis, types.BucklingLinearAnalysis,
                         types.TimeHistoryAnalysis, types.PushoverAnalysis,
                         types.ConcreteSectionsAnalysis, types.RetainingWallsAnalysis,
                         types.ConnectionsAnalysis,
                         types.CableNetworkAnalysis, types.PowerLinesAnalysis,
                         types.TanksAnalysis, types.CompositeBeamsAnalysis, types.SilosAnalysis,
                         types.GravityDamsAnalysis,
                         types.MasonryAnalysis,
                         types.SteelMembersAnalysis,
                         types.SlopesAnalysis, types.LiquefactionAnalysis,
                         types.SheetWallsAnalysis, types.SiteResponseAnalysis,
                         types.RecordSpectrumAnalysis,
                         types.SoilTestsAnalysis,
                         types.GroundImprovementAnalysis,
                         types.SoilStructureAnalysis,
                         types.PilesAnalysis,
                         types.HarmonicAnalysis, types.RandomVibrationAnalysis,
                         types.MovingLoadsAnalysis, types.FootfallAnalysis,
                         types.RaftAnalysis, types.StagedConstructionAnalysis,
                         types.SolidsAnalysis, types.FootingsAnalysis)
        self.assertEqual(len(analysis_branches), len(analysis_dtos))
        for branch, dto in zip(analysis_branches, analysis_dtos):
            self.assert_fields(dto, branch)
        winkler_branches = input_spec["$defs"]["winkler"]["oneOf"]
        winkler_dtos = (types.InputWinklerK, types.InputWinklerKyKz)
        self.assertEqual(len(winkler_branches), len(winkler_dtos))
        for branch, dto in zip(winkler_branches, winkler_dtos):
            self.assert_fields(dto, branch)
        self.assertEqual(typing.get_args(types.InputWinkler), winkler_dtos)
        result_methods = typing.get_args(typing.get_args(
            typing.get_type_hints(types.ResultsDocument)["methods"])[0])
        self.assertEqual(list(result_methods),
                         engine.schema("results/1")["properties"]["methods"]["items"]["enum"])
        methods = engine.schema("method-descriptor/1")
        self.assert_fields(types.MethodDescriptor, methods)
        for key, dto in (("workflow", types.WorkflowMethod),
                         ("quantity", types.MethodQuantity),
                         ("parameter", types.MethodParameter)):
            self.assert_fields(dto, methods["$defs"][key])
        self.assert_fields(types.MethodDimensions,
                           methods["$defs"]["workflow"]["properties"]["dimensions"])
        caps = engine.schema("capabilities/1")
        self.assert_fields(types.Capabilities, caps)
        for key, dto in (("schemas", types.SchemaCapability),
                         ("methods", types.MethodCapability)):
            self.assert_fields(dto, caps["properties"][key]["additionalProperties"])
        self.assert_fields(types.CombinationCapability, caps["properties"]["combinations"])
        usage = engine.schema("usage-report/1")
        self.assert_fields(types.UsageReport, usage)
        self.assert_fields(types.UsageFinding, usage["properties"]["findings"]["items"])
        matrices = engine.schema("matrices/1")
        fields = matrices["properties"]
        for dto, spec in ((types.MatricesDocument, matrices), (types.MatrixPart, fields["part"]),
                          (types.MatrixLocal, fields["local"]),
                          (types.MatrixJoint, fields["joints"]["items"]),
                          (types.MatrixEntries, matrices["$defs"]["entries"]),
                          (types.MatrixLoads, matrices["$defs"]["loads"]["items"])):
            self.assert_fields(dto, spec)


if __name__ == "__main__":
    unittest.main()
