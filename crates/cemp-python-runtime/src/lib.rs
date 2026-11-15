//! CEMP Python Engineering Worker Runtime (`cemp-python-runtime`).
//!
//! Provides deterministic Python interpreter discovery, trusted worker and capability
//! registration, bounded process lifecycle management over `cemp.worker.ipc` v1.0,
//! and typed parametric/scientific contracts (`cemp.python.worker.v1`).

pub mod discovery;
pub mod error;
pub mod manager;
pub mod parametric;
pub mod protocol;
pub mod registry;
pub mod scientific;

pub use discovery::{
    minimal_isolated_python_env, validate_candidate_executable_path, InterpreterCandidateReport,
    InterpreterDiscovery, PythonInterpreter, PythonRuntimeConfig, PythonRuntimeInfo,
    PythonRuntimeProfile, PythonVersion,
};
pub use error::{
    codes, sanitize_secrets, PythonDiagnosticSeverity, PythonRuntimeError, PythonWorkerDiagnostic,
};
pub use manager::{
    reject_client_override_fields, verify_worker_tree_containment, PythonWorkerExecutionResult,
    PythonWorkerHealth, PythonWorkerManager, PythonWorkerProcess, WorkerProcessHealthState,
};
pub use parametric::{
    rectangular_section_spec, validate_rectangular_section_payload, ParameterConstraint,
    ParameterDefinition, ParameterSet, ParametricModelDiagnostic, ParametricModelOutput,
    ParametricModelProvenance, ParametricModelRequest, ParametricModelResult, ParametricModelSpec,
    ParametricNumericalSemantics, ParametricParameter, MODEL_ID_RECTANGULAR_SECTION,
};
pub use protocol::{
    canonical_json_sha256, canonicalize_json, check_json_bounds, PythonVerificationState,
    PythonWorkerLimits, PythonWorkerRequest, PythonWorkerResponse, PythonWorkerResponseStatus,
    PYTHON_WORKER_PROTOCOL_VERSION, SUPPORTED_PYTHON_MAX_EXCL_MAJOR,
    SUPPORTED_PYTHON_MAX_EXCL_MINOR, SUPPORTED_PYTHON_MIN_MAJOR, SUPPORTED_PYTHON_MIN_MINOR,
};
pub use registry::{
    builtin_core_worker_spec, builtin_scientific_worker_spec, PythonOperationSpec,
    PythonWorkerCapability, PythonWorkerManifest, PythonWorkerRegistry, PythonWorkerSpec,
    WorkerLifecycleMode, WORKER_ID_PYTHON_CORE, WORKER_ID_PYTHON_SCIENTIFIC,
};
pub use scientific::{
    validate_linear_system_payload, LinearSystemMetrics, LinearSystemSolveRequest,
    LinearSystemSolveResult, NumericalSemanticsMode, ScientificNumericalSemantics,
    MAX_MATRIX_DIMENSION, OP_LINEAR_SYSTEM_SOLVE,
};
