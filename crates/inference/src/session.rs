use std::borrow::Cow;
use std::path::Path;

use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use ort::value::{Tensor, Value};

use crate::error::{ErrorCode, InferenceError};

/// Builds an ONNX session with CPU-only, bounded execution.
///
/// Intra-op threads are bounded so a large model cannot spawn one thread per core and starve the UI.
pub(crate) fn open_session(
    path: &Path,
    what: &str,
    threads: usize,
) -> Result<Session, InferenceError> {
    let path_display = path.display().to_string();
    Session::builder()
        .map_err(|e| ort_error(what, &path_display, e))?
        .with_optimization_level(GraphOptimizationLevel::Level3)
        .map_err(|e| ort_error(what, &path_display, e))?
        .with_intra_threads(threads)
        .map_err(|e| ort_error(what, &path_display, e))?
        .commit_from_file(path)
        .map_err(|e| ort_error(what, &path_display, e))
}

/// Wraps any ONNX Runtime error, including the typed builder errors, into an actionable one.
fn ort_error<E: std::fmt::Display>(what: &str, path: &str, error: E) -> InferenceError {
    InferenceError::new(
        ErrorCode::ModelUnreadable,
        format!(
            "ONNX Runtime could not load {what} at {path}: {error}. Re-run prepare_models; if the digest still verifies, the export is incompatible with this runtime version."
        ),
    )
}

/// True when the loaded graph declares an input with this name.
///
/// Exports differ: some carry an `attention_mask`, some bake padding in. Feeding an input the graph
/// does not declare is a hard error in ONNX Runtime, so the caller must check first.
pub(crate) fn declares_input(session: &Session, name: &str) -> bool {
    session.inputs().iter().any(|input| input.name() == name)
}

/// Runs `session` with the named inputs and returns the named output as `f32`.
///
/// # Errors
/// Returns [`ErrorCode::UnexpectedModelOutput`] when the output is absent or not `f32`, and
/// [`ErrorCode::Runtime`] when the graph itself fails.
pub(crate) fn run_named_f32(
    session: &mut Session,
    what: &str,
    inputs: Vec<(&'static str, Value)>,
    output_name: &str,
) -> Result<Vec<f32>, InferenceError> {
    let inputs: Vec<(Cow<'_, str>, Value)> = inputs
        .into_iter()
        .map(|(name, value)| (Cow::Borrowed(name), value))
        .collect();
    let outputs = session.run(inputs).map_err(|e| {
        InferenceError::new(ErrorCode::Runtime, format!("{what} inference failed: {e}"))
    })?;
    let value: &Value = outputs.get(output_name).ok_or_else(|| {
        InferenceError::new(
            ErrorCode::UnexpectedModelOutput,
            format!("{what} did not produce the expected output {output_name}"),
        )
    })?;
    let array = value.try_extract_array::<f32>().map_err(|e| {
        InferenceError::new(
            ErrorCode::UnexpectedModelOutput,
            format!("{what} output {output_name} is not a float32 tensor: {e}"),
        )
    })?;
    let mut out = Vec::with_capacity(array.len());
    for value in array.iter() {
        out.push(*value);
    }
    Ok(out)
}

/// Builds an `i64` 2-D tensor for token ids and attention masks.
///
/// # Errors
/// Returns [`ErrorCode::UnexpectedModelOutput`] when the tensor cannot be constructed.
pub(crate) fn i64_tensor(
    name: &str,
    rows: usize,
    cols: usize,
    data: Vec<i64>,
) -> Result<Value, InferenceError> {
    Tensor::from_array((vec![rows as i64, cols as i64], data))
        .map_err(|e| {
            InferenceError::new(
                ErrorCode::UnexpectedModelOutput,
                format!("could not build input tensor {name}: {e}"),
            )
        })
        .map(Value::from)
}

/// Builds an `f32` N-D tensor for image pixels.
///
/// # Errors
/// Returns [`ErrorCode::UnexpectedModelOutput`] when the tensor cannot be constructed.
pub(crate) fn f32_tensor(
    name: &str,
    shape: Vec<i64>,
    data: Vec<f32>,
) -> Result<Value, InferenceError> {
    Tensor::from_array((shape, data))
        .map_err(|e| {
            InferenceError::new(
                ErrorCode::UnexpectedModelOutput,
                format!("could not build input tensor {name}: {e}"),
            )
        })
        .map(Value::from)
}
