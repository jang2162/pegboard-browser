//! A recording read through the core API socket for this machine's relay (phase 5 S10, S12):
//! `recording.model` and `recording.frame`. The socket has no caller of its own (anyone with
//! the same uid reaches it, and could read the files anyway); the relay decides which device
//! may ask for which recording (its `recording` channel).
//!
//! - `recording.model {recordingId}` answers the replay model the built-in page gets from
//!   `recordings.get` (`model_json`, the same function), or `limit_exceeded` above
//!   `MAX_MODEL_BYTES`.
//! - `recording.frame {recordingId, name}` answers `{name, bytes, data}` (`data`: standard
//!   base64, as `files.get`) for a frame name the page's `recordings.frame` takes
//!   (`read_named_frame`, the same check) that the recording's screen index names as a frame
//!   recorded while the screen was on (`model::frame_recorded`). Anything else:
//!   `file_not_found`; above `MAX_FRAME_BYTES`: `file_too_large`.
//!
//! These read files: call them off the async threads.

use pegboard_protocol::{codes, FileData, RpcError};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::Value;

use crate::actionlog::recording_dir;
use crate::paths::Paths;
use crate::recording::config::RecordingConfig;

/// Phase 4's application message limit: the whole answer, model and JSON-RPC envelope.
pub const MAX_MODEL_BYTES: usize = 16 * 1024 * 1024;
/// Room left for the envelope around the model (`{"jsonrpc":"2.0","id":…,"result":…,
/// "error":null}`, well under this).
pub const MODEL_ENVELOPE: usize = 4 * 1024;

/// Whether a model of `len` bytes goes out within the message limit with its envelope.
pub fn model_fits(len: usize) -> bool {
    len <= MAX_MODEL_BYTES - MODEL_ENVELOPE
}
/// The largest frame sent.
pub const MAX_FRAME_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ModelParams {
    recording_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FrameParams {
    recording_id: String,
    name: String,
}

fn rpc_error(code: &str, message: impl Into<String>) -> RpcError {
    RpcError {
        code: code.to_string(),
        message: message.into(),
        data: None,
    }
}

fn params<T: DeserializeOwned>(p: &Value) -> Result<T, RpcError> {
    serde_json::from_value(p.clone())
        .map_err(|e| rpc_error(codes::INVALID_PARAMS, format!("bad params: {e}")))
}

/// `recording.model` and `recording.frame`; `None` for any other method. `config`: the
/// recording settings in force (their screen-off domains).
pub fn recording_method(
    paths: &Paths,
    config: &RecordingConfig,
    method: &str,
    p: &Value,
) -> Option<Result<Value, RpcError>> {
    match method {
        "recording.model" => Some(params(p).and_then(|p: ModelParams| model(paths, &p))),
        "recording.frame" => Some(params(p).and_then(|p: FrameParams| frame(paths, config, &p))),
        _ => None,
    }
}

fn model(paths: &Paths, p: &ModelParams) -> Result<Value, RpcError> {
    let model = super::model_json(paths, &p.recording_id).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound
        | std::io::ErrorKind::InvalidInput
        | std::io::ErrorKind::InvalidData => {
            rpc_error(codes::RECORDING_NOT_FOUND, "no such recording")
        }
        _ => rpc_error(codes::INTERNAL, "could not read the recording"),
    })?;
    let size = serde_json::to_vec(&model).map_or(usize::MAX, |b| b.len());
    if !model_fits(size) {
        return Err(rpc_error(
            codes::LIMIT_EXCEEDED,
            "the recording is too large to send (its model is over 16 MiB)",
        ));
    }
    Ok(model)
}

fn frame(paths: &Paths, config: &RecordingConfig, p: &FrameParams) -> Result<Value, RpcError> {
    let not_found = || rpc_error(codes::FILE_NOT_FOUND, "no such frame");
    let dir = recording_dir(paths, &p.recording_id).map_err(|_| not_found())?;
    let (target, file) = p.name.split_once('/').ok_or_else(not_found)?;
    let recorded = super::model::frame_recorded(&dir, target, file, |url| config.screen_off(url))
        .map_err(|_| not_found())?;
    if !recorded {
        return Err(not_found());
    }
    let bytes =
        super::read_named_frame(paths, &p.recording_id, &p.name, MAX_FRAME_BYTES).map_err(|e| {
            match e.kind() {
                std::io::ErrorKind::FileTooLarge => {
                    rpc_error(codes::FILE_TOO_LARGE, "the frame is over 8 MiB")
                }
                _ => not_found(),
            }
        })?;
    serde_json::to_value(FileData {
        name: p.name.clone(),
        bytes: bytes.len() as u64,
        data: data_encoding::BASE64.encode(&bytes),
    })
    .map_err(|e| rpc_error(codes::INTERNAL, e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_model_leaves_room_for_its_envelope() {
        let most = MAX_MODEL_BYTES - MODEL_ENVELOPE;
        assert!(model_fits(most));
        assert!(!model_fits(most + 1));
        assert!(!model_fits(MAX_MODEL_BYTES));
        // The largest model that fits, in the largest envelope the socket writes, is within
        // the message limit.
        let model = Value::String("x".repeat(most - 2));
        let r = pegboard_protocol::Response {
            jsonrpc: "2.0".into(),
            id: u64::MAX,
            result: Some(model),
            error: None,
        };
        assert!(serde_json::to_vec(&r).unwrap().len() <= MAX_MODEL_BYTES);
    }
}
