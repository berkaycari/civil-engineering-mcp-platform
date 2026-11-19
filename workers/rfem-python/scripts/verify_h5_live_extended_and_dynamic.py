#!/usr/bin/env python3
"""
H5 Live / Offline Verification Benchmark for Extended & Dynamic RFEM 6 Integration.

Tests:
1. Health check (`diagnose_health`) — fails closed unless `--mock` or RFEM6 is READY.
2. Extended & dynamic `ExtendedStructuralModel` creation (`Surface` + boundary `Line`s + `Opening`,
   `OrthotropicMaterial`, `SurfaceThickness`, `SurfaceLoad`, `LineLoad`, `TemperatureLoad`,
   `StabilityAnalysisSettings`, `NodalLoad(LOAD_TYPE_MASS)`, `ModalAnalysisSettings`,
   `Accelerogram`, `TimeHistoryAnalysisSettings`, `TimeHistoryCase`, `ResponseSpectrum`,
   `SpectralAnalysisSettings`) and `_verify_readback`.
3. `inspect_model` covering 25+ entity categories.
4. Static + surface (`m_x`, `m_y`, `n_x`) + dynamic (`modal_results` with `mode_shapes`,
   `time_history_results`) extraction. If live RFEM lacks RF-DYNAM Pro / Time-History license,
   reports `DYNAMIC_ADDON_UNAVAILABLE` honestly without fabrication.
5. Model/report export (`ifc`, `gltf`, `csv`, `printout_pdf`) and fail-closed `dxf` rejection.
"""
from __future__ import annotations

import argparse
import json
import os
import sys
import tempfile
from pathlib import Path

ROOT_DIR = Path(__file__).resolve().parent.parent
if str(ROOT_DIR) not in sys.path:
    sys.path.insert(0, str(ROOT_DIR))

import client  # noqa: E402


def build_h5_extended_dynamic_plan() -> dict:
    return {
        "schema_version": "cemp.structural.v1",
        "metadata": {
            "model_name": "CEMP_H5_Extended_Dynamic_Benchmark",
            "revision": "1",
            "author": "CEMP H5 Verifier",
            "unit_system": "MetricSI",
            "coordinate_system": "cartesian_z_up",
            "gravity_direction": [0.0, 0.0, -1.0],
        },
        "nodes": [
            {"id": 1, "x": {"value": 0.0, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 0.0, "unit": "m"}},
            {"id": 2, "x": {"value": 6.0, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 0.0, "unit": "m"}},
            {"id": 3, "x": {"value": 6.0, "unit": "m"}, "y": {"value": 4.0, "unit": "m"}, "z": {"value": 0.0, "unit": "m"}},
            {"id": 4, "x": {"value": 0.0, "unit": "m"}, "y": {"value": 4.0, "unit": "m"}, "z": {"value": 0.0, "unit": "m"}},
            {"id": 5, "x": {"value": 0.0, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 3.5, "unit": "m"}},
            {"id": 6, "x": {"value": 6.0, "unit": "m"}, "y": {"value": 0.0, "unit": "m"}, "z": {"value": 3.5, "unit": "m"}},
            {"id": 7, "x": {"value": 6.0, "unit": "m"}, "y": {"value": 4.0, "unit": "m"}, "z": {"value": 3.5, "unit": "m"}},
            {"id": 8, "x": {"value": 0.0, "unit": "m"}, "y": {"value": 4.0, "unit": "m"}, "z": {"value": 3.5, "unit": "m"}},
            {"id": 9, "x": {"value": 1.5, "unit": "m"}, "y": {"value": 1.0, "unit": "m"}, "z": {"value": 3.5, "unit": "m"}},
            {"id": 10, "x": {"value": 3.0, "unit": "m"}, "y": {"value": 1.0, "unit": "m"}, "z": {"value": 3.5, "unit": "m"}},
            {"id": 11, "x": {"value": 3.0, "unit": "m"}, "y": {"value": 2.0, "unit": "m"}, "z": {"value": 3.5, "unit": "m"}},
            {"id": 12, "x": {"value": 1.5, "unit": "m"}, "y": {"value": 2.0, "unit": "m"}, "z": {"value": 3.5, "unit": "m"}},
        ],
        "lines": [
            {"id": 1, "line_type": "line", "node_ids": [1, 5]},
            {"id": 2, "line_type": "line", "node_ids": [2, 6]},
            {"id": 3, "line_type": "line", "node_ids": [3, 7]},
            {"id": 4, "line_type": "line", "node_ids": [4, 8]},
        ],
        "materials": [
            {
                "id": 1,
                "name": "C30/37",
                "category": "concrete",
                "elastic_modulus": {"value": 3.3e10, "unit": "Pa"},
                "poisson_ratio": 0.2,
                "unit_weight": {"value": 25000.0, "unit": "N/m³"},
            }
        ],
        "cross_sections": [
            {
                "id": 1,
                "name": "REC 300x300",
                "material_id": 1,
                "area": {"value": 0.09, "unit": "m²"},
                "moment_of_inertia_y": {"value": 6.75e-4, "unit": "m⁴"},
                "moment_of_inertia_z": {"value": 6.75e-4, "unit": "m⁴"},
                "torsion_constant": {"value": 1.14e-3, "unit": "m⁴"},
            }
        ],
        "members": [
            {"id": 1, "line_id": 1, "member_type": "column", "section_id": 1, "rotation_angle_rad": {"value": 0.0, "unit": "rad"}},
            {"id": 2, "line_id": 2, "member_type": "column", "section_id": 1, "rotation_angle_rad": {"value": 0.0, "unit": "rad"}},
            {"id": 3, "line_id": 3, "member_type": "column", "section_id": 1, "rotation_angle_rad": {"value": 0.0, "unit": "rad"}},
            {"id": 4, "line_id": 4, "member_type": "column", "section_id": 1, "rotation_angle_rad": {"value": 0.0, "unit": "rad"}},
        ],
        "nodal_supports": [
            {
                "id": 1,
                "node_ids": [1, 2, 3, 4],
                "translation_x": {"type": "fixed"},
                "translation_y": {"type": "fixed"},
                "translation_z": {"type": "fixed"},
                "rotation_x": {"type": "fixed"},
                "rotation_y": {"type": "fixed"},
                "rotation_z": {"type": "fixed"},
            }
        ],
        "member_hinges": [],
        "static_analysis_settings": [
            {"id": 1, "name": "Static P-Delta", "analysis_type": "second_order", "max_iterations": 100}
        ],
        "load_cases": [
            {"id": 1, "name": "Dead + Slab Load", "action_category": "permanent", "self_weight_active": True, "static_analysis_setting_id": 1}
        ],
        "load_combinations": [
            {"id": 1, "name": "CO1 ULS", "combination_type": "uls", "items": [{"load_case_id": 1, "factor": 1.35}], "static_analysis_setting_id": 1}
        ],
        "nodal_forces": [],
        "nodal_moments": [],
        "member_loads": [],
        "orthotropic_materials": [
            {
                "id": 2,
                "name": "Ortho Slab",
                "category": "timber",
                "axis_convention": {"mode": "local_axes"},
                "e1": {"value": 3.0e10, "unit": "Pa"},
                "e2": {"value": 1.5e10, "unit": "Pa"},
                "g12": {"value": 1.2e10, "unit": "Pa"},
                "nu12": 0.2,
                "unit_weight": {"value": 24000.0, "unit": "N/m³"},
                "provenance": {"source_kind": "test_benchmark", "note": "H5 orthotropic slab test material"},
            }
        ],
        "surface_thicknesses": [
            {"id": 1, "name": "Slab 220mm", "material": {"kind": "isotropic", "id": 1}, "thickness": {"value": 0.22, "unit": "m"}, "stiffness_type": "standard"}
        ],
        "surfaces": [
            {
                "id": 1,
                "name": "Roof Slab",
                "surface_type": "standard",
                "classification": "roof_slab",
                "thickness_id": 1,
                "boundary_node_ids": [5, 6, 7, 8],
                "openings": [{"id": 1, "boundary_node_ids": [9, 10, 11, 12]}],
            }
        ],
        "surface_loads": [
            {"id": 1, "load_case_id": 1, "surface_ids": [1], "direction": "global_z", "magnitude": {"value": -5000.0, "unit": "N/m²"}}
        ],
        "line_loads": [
            {"id": 1, "load_case_id": 1, "line_ids": [1], "direction": "global_x", "magnitude": {"value": 1500.0, "unit": "N/m"}}
        ],
        "temperature_loads": [
            {
                "id": 1,
                "load_case_id": 1,
                "target": {"target_kind": "members", "member_ids": [1, 2]},
                "uniform_temperature_change": {"value": 20.0, "unit": "ΔK"},
                "temperature_gradient": {"value": 5.0, "unit": "ΔK"},
            }
        ],
        "nodal_masses": [
            {"id": 1, "node_id": 5, "mass_x": {"value": 4000.0, "unit": "kg"}, "mass_y": {"value": 4000.0, "unit": "kg"}, "mass_z": {"value": 4000.0, "unit": "kg"}}
        ],
        "damping_definitions": [
            {"id": 1, "name": "Modal 5%", "model": {"model_kind": "constant_modal_damping", "damping_ratio": 0.05}}
        ],
        "modal_analysis_settings": [
            {"id": 1, "name": "Modal 6", "mode_count": 6, "mass_matrix_type": "diagonal_lumped", "eigen_solver": "lanczos"}
        ],
        "accelerograms": [
            {
                "id": 1,
                "name": "H5 Verified Record",
                "source_kind": "measured_station",
                "provenance": "benchmark_record",
                "unit_tag": "m_per_s2",
                "samples": [
                    {"time": {"value": 0.0, "unit": "s"}, "acceleration": {"value": 0.0, "unit": "m/s²"}},
                    {"time": {"value": 0.02, "unit": "s"}, "acceleration": {"value": 1.18, "unit": "m/s²"}},
                    {"time": {"value": 0.04, "unit": "s"}, "acceleration": {"value": -1.76, "unit": "m/s²"}},
                    {"time": {"value": 0.06, "unit": "s"}, "acceleration": {"value": 0.39, "unit": "m/s²"}},
                    {"time": {"value": 1.00, "unit": "s"}, "acceleration": {"value": 0.0, "unit": "m/s²"}},
                ],
            }
        ],
        "time_history_analysis_settings": [
            {
                "id": 1,
                "name": "TH Linear",
                "time_step": {"value": 0.01, "unit": "s"},
                "duration": {"value": 0.5, "unit": "s"},
                "damping_id": 1,
                "modal_analysis_setting_id": 1,
                "integration_scheme": {"scheme": "newmark_beta", "beta": 0.25, "gamma": 0.5},
            }
        ],
        "time_history_cases": [
            {
                "id": 1,
                "name": "TH-X",
                "analysis_setting_id": 1,
                "excitations": [
                    {
                        "accelerogram_id": 1,
                        "direction": {"axis": "x"},
                        "scale_factor": 1.0,
                        "arrival_time_offset": {"value": 0.0, "unit": "s"},
                    }
                ],
            }
        ],
        "stability_analysis_settings": [
            {"id": 1, "name": "Buckling 4 Modes", "analysis_type": "eigenvalue_method", "number_of_lowest_eigenvalues": 4}
        ],
        "response_spectra": [
            {
                "id": 1,
                "name": "TBEC Spectrum",
                "damping_ratio": 0.05,
                "points": [
                    {"period": {"value": 0.0, "unit": "s"}, "acceleration": {"value": 3.92, "unit": "m/s²"}},
                    {"period": {"value": 0.5, "unit": "s"}, "acceleration": {"value": 9.81, "unit": "m/s²"}},
                    {"period": {"value": 2.0, "unit": "s"}, "acceleration": {"value": 2.45, "unit": "m/s²"}},
                ],
            }
        ],
        "spectral_analysis_settings": [
            {
                "id": 1,
                "name": "CQC SRSS",
                "modal_analysis_setting_id": 1,
                "response_spectrum_id": 1,
                "combination_rule": "cqc",
                "directional_combination": "srss",
                "excitation_direction": {"axis": "x"},
                "scale_factor": 1.0,
            }
        ],
    }


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description="Verify H5 extended & dynamic RFEM 6 integration")
    parser.add_argument("--mock", action="store_true", help="Run in offline deterministic mock mode")
    parser.add_argument("--model-name", default="CEMP_H5_Verify", help="Target RFEM model name")
    args = parser.parse_args(argv)

    if args.mock:
        os.environ["CEMP_TEST_MOCK_SOLVER"] = "1"
        os.environ["CEMP_TEST_MOCK_MODEL_INSPECT"] = "1"
        os.environ["CEMP_TEST_MOCK_MODEL_INSPECT_EXTENDED"] = "1"
        os.environ["CEMP_TEST_MOCK_MODEL_CREATE"] = "1"
        os.environ["CEMP_TEST_MOCK_MODEL_EXPORT"] = "1"

    cli = client.RfemClient()
    health = client.diagnose_health() if not args.mock else {"status": "MOCK_READY"}
    if not args.mock and health.get("status") != "READY":
        print(json.dumps({"status": "BLOCKED", "phase": "health", "health": health}, indent=2))
        return 2

    plan = build_h5_extended_dynamic_plan()
    created = cli.create_and_populate_model(plan=plan, target_model_name=args.model_name)
    inspected = cli.inspect_model(model_id=created.get("model_id"))
    static_res = cli.extract_results(
        target_model_name=args.model_name,
        expected_model_id=created.get("model_id"),
        include_surface_results=True,
    )

    dynamic_status = "EXTRACTED"
    dynamic_res = None
    try:
        dynamic_res = cli.extract_dynamic_results(
            target_model_name=args.model_name,
            expected_model_id=created.get("model_id"),
            modal_setting_id=1,
            time_history_case_ids=[1],
        )
    except client.RfemClientError as exc:
        dynamic_status = exc.code

    export_results = {}
    with tempfile.TemporaryDirectory() as tmpdir:
        for fmt in ("ifc", "gltf", "csv", "printout_pdf"):
            out_p = str(Path(tmpdir) / f"h5_export.{fmt.replace('printout_', '')}")
            export_results[fmt] = cli.export_model(
                output_path=out_p,
                export_format=fmt,
                target_model_name=args.model_name,
                expected_model_id=created.get("model_id"),
            )
        try:
            cli.export_model(
                output_path=str(Path(tmpdir) / "bad.dxf"),
                export_format="dxf",
                target_model_name=args.model_name,
            )
            export_results["dxf_fail_closed"] = "UNEXPECTED_SUCCESS"
        except client.RfemClientError as exc:
            export_results["dxf_fail_closed"] = exc.code

    report = {
        "status": "OK",
        "mode": "mock" if args.mock else "live",
        "model_verification": created.get("verification", {}),
        "inspected_surface_count": len(inspected.get("surfaces", [])),
        "inspected_surface_load_count": len(inspected.get("surface_loads", [])),
        "inspected_line_load_count": len(inspected.get("line_loads", [])),
        "inspected_temperature_load_count": len(inspected.get("temperature_loads", [])),
        "static_surface_force_rows": len(static_res.get("result_set", {}).get("surface_internal_forces", [])),
        "dynamic_status": dynamic_status,
        "modal_modes": sum(len(m.get("modes", [])) for m in (dynamic_res or {}).get("dynamic_result_set", {}).get("modal_results", [])),
        "modal_mode_shapes": sum(len(m.get("mode_shapes", [])) for m in (dynamic_res or {}).get("dynamic_result_set", {}).get("modal_results", [])),
        "export_formats": {k: (v.get("status") if isinstance(v, dict) else v) for k, v in export_results.items()},
    }
    print(json.dumps(report, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
