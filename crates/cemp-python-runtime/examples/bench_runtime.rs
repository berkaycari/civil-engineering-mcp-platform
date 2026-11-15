//! Micro-benchmark harness for M8 Python runtime discovery, IPC handshake, warm vs fresh lifecycle, and op latency.

use cemp_python_runtime::{
    InterpreterDiscovery, LinearSystemSolveRequest, ParameterSet, ParametricModelRequest,
    ParametricParameter, PythonRuntimeConfig, PythonWorkerManager, WorkerLifecycleMode,
    MODEL_ID_RECTANGULAR_SECTION,
};
use serde_json::json;
use std::path::PathBuf;
use std::time::Instant;

#[tokio::main]
async fn main() {
    let worker_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("workers")
        .join("python-runtime");

    let cfg = PythonRuntimeConfig::for_worker_root(&worker_root);

    let t0 = Instant::now();
    let info = InterpreterDiscovery::discover(&cfg).await;
    let discovery_ms = t0.elapsed().as_secs_f64() * 1000.0;

    if !info.available {
        eprintln!("Python runtime unavailable; cannot run benchmark.");
        std::process::exit(1);
    }
    let interp = info.selected_interpreter.clone().unwrap();
    println!(
        "interpreter={} version={} profile={:?} numpy={} scipy={}",
        interp.canonical_executable.display(),
        interp.version,
        interp.profile,
        interp.packages.get("numpy").cloned().unwrap_or_default(),
        interp.packages.get("scipy").cloned().unwrap_or_default()
    );
    println!("discovery_cold_ms={discovery_ms:.2}");

    let mgr = PythonWorkerManager::with_default_registry(cfg).unwrap();

    // First cold op on ReuseWarmWorker (includes spawn + IPC handshake + health op)
    let t_cold = Instant::now();
    let r1 = mgr
        .execute("cemp.runtime.health.v1", json!({}))
        .await
        .unwrap();
    let cold_total_ms = t_cold.elapsed().as_secs_f64() * 1000.0;
    println!(
        "warm_worker_first_call_total_ms={cold_total_ms:.2} op_exec_ms={}",
        r1.duration_ms
    );

    // Warm reused parametric calls (N=20)
    let mut params = ParameterSet::new();
    params.insert(
        "width".into(),
        ParametricParameter {
            value: json!("300"),
            unit: "mm".into(),
        },
    );
    params.insert(
        "height".into(),
        ParametricParameter {
            value: json!("500"),
            unit: "mm".into(),
        },
    );
    let param_req = ParametricModelRequest {
        model_id: MODEL_ID_RECTANGULAR_SECTION.into(),
        parameters: params,
        output_length_unit: Some("cm".into()),
        model_revision: 1,
    };

    let mut warm_param_samples = Vec::new();
    for _ in 0..20 {
        let t = Instant::now();
        let _ = mgr.evaluate_parametric(&param_req).await.unwrap();
        warm_param_samples.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    let warm_param_avg = warm_param_samples.iter().sum::<f64>() / warm_param_samples.len() as f64;
    warm_param_samples.sort_by(|a, b| a.total_cmp(b));
    println!(
        "warm_parametric_avg_ms={warm_param_avg:.3} median_ms={:.3} min_ms={:.3} max_ms={:.3}",
        warm_param_samples[warm_param_samples.len() / 2],
        warm_param_samples[0],
        warm_param_samples[warm_param_samples.len() - 1]
    );

    // Fresh process per operation parametric calls (N=5)
    let mut fresh_samples = Vec::new();
    for _ in 0..5 {
        let t = Instant::now();
        let _ = mgr
            .execute_with_lifecycle(
                MODEL_ID_RECTANGULAR_SECTION,
                param_req.to_worker_payload().unwrap(),
                Some(WorkerLifecycleMode::FreshProcessPerOperation),
            )
            .await
            .unwrap();
        fresh_samples.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    let fresh_avg = fresh_samples.iter().sum::<f64>() / fresh_samples.len() as f64;
    println!("fresh_process_parametric_avg_ms={fresh_avg:.2}");

    // Scientific linear system cold spawn+solve vs warm solve (10x10 system)
    if interp.packages.contains_key("numpy") {
        let n = 10;
        let mut matrix_a = vec![vec![0.0_f64; n]; n];
        let mut vector_b = vec![1.0_f64; n];
        for i in 0..n {
            matrix_a[i][i] = 4.0;
            if i > 0 {
                matrix_a[i][i - 1] = -1.0;
            }
            if i + 1 < n {
                matrix_a[i][i + 1] = -1.0;
            }
            vector_b[i] = (i + 1) as f64;
        }
        let sci_req = LinearSystemSolveRequest {
            matrix_a,
            vector_b,
            matrix_unit: "kN/m".into(),
            rhs_unit: "kN".into(),
            solution_unit: "m".into(),
            condition_threshold: None,
            residual_tolerance: None,
        };

        let t_sci_cold = Instant::now();
        let _ = mgr.solve_linear_system(&sci_req).await.unwrap();
        let sci_cold_ms = t_sci_cold.elapsed().as_secs_f64() * 1000.0;

        let mut sci_warm = Vec::new();
        for _ in 0..10 {
            let t = Instant::now();
            let _ = mgr.solve_linear_system(&sci_req).await.unwrap();
            sci_warm.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        let sci_warm_avg = sci_warm.iter().sum::<f64>() / sci_warm.len() as f64;
        println!(
            "scientific_10x10_cold_ms={sci_cold_ms:.2} scientific_10x10_warm_avg_ms={sci_warm_avg:.3}"
        );
    }

    let t_shut = Instant::now();
    mgr.shutdown_all().await;
    let shut_ms = t_shut.elapsed().as_secs_f64() * 1000.0;
    println!("shutdown_all_ms={shut_ms:.2}");
}
