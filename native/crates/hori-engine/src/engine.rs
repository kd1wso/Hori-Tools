use std::fs::{self, File};
use std::io::{Read, Seek, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tempfile::NamedTempFile;

use crate::inspection::inspect;
use crate::modules::{self, Converter};
use crate::{
    ConversionRequest, ConversionResult, EngineError, EngineInfo, ErrorCode, Progress,
    ProgressStage, MAX_INPUT_BYTES, MAX_OUTPUT_BYTES,
};

#[derive(Debug, Clone, Default)]
pub struct CancellationToken(Arc<AtomicBool>);

impl CancellationToken {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    pub(crate) fn check(&self) -> Result<(), EngineError> {
        if self.is_cancelled() {
            Err(EngineError::new(
                ErrorCode::Cancelled,
                "Conversion cancelled",
            ))
        } else {
            Ok(())
        }
    }
}

pub struct ConversionEngine {
    converters: Vec<Converter>,
}

impl Default for ConversionEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl ConversionEngine {
    pub fn new() -> Self {
        Self {
            converters: modules::registry(),
        }
    }

    pub fn info(&self) -> EngineInfo {
        EngineInfo {
            protocol_version: 1,
            engine_version: env!("CARGO_PKG_VERSION"),
            capabilities: self.converters.iter().map(Converter::capability).collect(),
            image_formats: modules::images::format_capabilities(),
        }
    }

    /// Callbacks run on the caller's thread. Cancellation is cooperative; parsing
    /// is bounded by input size. Publication is the final commit point.
    pub fn convert(
        &self,
        request: &ConversionRequest,
        cancel: &CancellationToken,
        mut progress: impl FnMut(Progress),
    ) -> Result<ConversionResult, EngineError> {
        cancel.check()?;
        if request.limits.input_bytes > MAX_INPUT_BYTES
            || request.limits.output_bytes > MAX_OUTPUT_BYTES
        {
            return Err(EngineError::new(
                ErrorCode::InvalidRequest,
                "Limits cannot exceed engine hard caps",
            ));
        }
        let converter = self
            .converters
            .iter()
            .find(|route| route.id == request.converter_id)
            .ok_or_else(|| {
                EngineError::new(ErrorCode::UnsupportedConversion, "Unknown converter ID")
            })?;
        let metadata = fs::metadata(&request.input).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                EngineError::new(ErrorCode::InputMissing, "Input does not exist")
            } else {
                error.into()
            }
        })?;
        if !metadata.is_file() {
            return Err(EngineError::new(
                ErrorCode::InvalidInput,
                "Input must be a regular file",
            ));
        }
        if metadata.len() > request.limits.input_bytes {
            return Err(EngineError::new(
                ErrorCode::InputLimit,
                "Input limit exceeded",
            ));
        }
        let parent = request
            .output
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        if !parent.is_dir() {
            return Err(EngineError::new(
                ErrorCode::MissingParent,
                "Output parent must already be a directory",
            ));
        }
        match fs::symlink_metadata(&request.output) {
            Ok(_) => {
                return Err(EngineError::new(
                    ErrorCode::OutputExists,
                    "Output already exists",
                ));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let mut input = File::open(&request.input)?;
        let mut bytes = Vec::new();
        let mut chunk = [0; 8192];
        progress(Progress {
            stage: ProgressStage::Reading,
            bytes: 0,
        });
        loop {
            cancel.check()?;
            let count = input.read(&mut chunk)?;
            if count == 0 {
                break;
            }
            if bytes.len() as u64 + count as u64 > request.limits.input_bytes {
                return Err(EngineError::new(
                    ErrorCode::InputLimit,
                    "Input limit exceeded",
                ));
            }
            bytes.extend_from_slice(&chunk[..count]);
            progress(Progress {
                stage: ProgressStage::Reading,
                bytes: bytes.len() as u64,
            });
        }
        cancel.check()?;
        let kind = inspect(&bytes);
        cancel.check()?;
        if !(converter.accepts)(kind) {
            return Err(EngineError::new(
                ErrorCode::UnsupportedContent,
                "Detected content is not accepted by this converter",
            ));
        }
        progress(Progress {
            stage: ProgressStage::Converting,
            bytes: 0,
        });
        cancel.check()?;
        let mut temporary = NamedTempFile::new_in(parent)?;
        let mut writer = BoundedWriter {
            inner: temporary.as_file_mut(),
            limit: request.limits.output_bytes,
            written: 0,
            exceeded: false,
            cancel,
        };
        let mut options = request.options.clone();
        if converter.input_mime.starts_with("image/") {
            let image = options.image.get_or_insert_with(Default::default);
            image.limits.max_output_bytes = image
                .limits
                .max_output_bytes
                .min(request.limits.output_bytes);
            image.limits.max_input_bytes =
                image.limits.max_input_bytes.min(request.limits.input_bytes);
        }
        let converted = converter.execute(&bytes, &mut writer, cancel, &options);
        let output_bytes = writer.written;
        let exceeded = writer.exceeded;
        cancel.check()?;
        if exceeded {
            return Err(EngineError::new(
                ErrorCode::OutputLimit,
                "Output limit exceeded",
            ));
        }
        let warnings = converted?;
        progress(Progress {
            stage: ProgressStage::Validating,
            bytes: 0,
        });
        cancel.check()?;
        temporary.as_file_mut().rewind()?;
        let mut actual = Vec::new();
        loop {
            cancel.check()?;
            let count = temporary.as_file_mut().read(&mut chunk)?;
            if count == 0 {
                break;
            }
            if actual.len() as u64 + count as u64 > request.limits.output_bytes {
                return Err(EngineError::new(
                    ErrorCode::OutputLimit,
                    "Validation output limit exceeded",
                ));
            }
            actual.extend_from_slice(&chunk[..count]);
            progress(Progress {
                stage: ProgressStage::Validating,
                bytes: actual.len() as u64,
            });
        }
        converter.validate(&bytes, &actual, cancel, &options)?;
        temporary.as_file_mut().sync_all()?;
        progress(Progress {
            stage: ProgressStage::Committing,
            bytes: output_bytes,
        });
        cancel.check()?;
        // Same-directory publication never replaces a target. Error paths drop
        // the tempfile, including the file carried by a persistence error.
        temporary
            .persist_noclobber(&request.output)
            .map_err(|error| {
                let code = if error.error.kind() == std::io::ErrorKind::AlreadyExists {
                    ErrorCode::OutputExists
                } else {
                    ErrorCode::Io
                };
                EngineError::new(code, error.error.to_string())
            })?;
        progress(Progress {
            stage: ProgressStage::Complete,
            bytes: output_bytes,
        });
        Ok(ConversionResult {
            converter_id: converter.id.into(),
            output: request.output.clone(),
            input_bytes: bytes.len() as u64,
            output_bytes,
            warnings,
        })
    }
}

struct BoundedWriter<'a> {
    inner: &'a mut File,
    limit: u64,
    written: u64,
    exceeded: bool,
    cancel: &'a CancellationToken,
}

impl Write for BoundedWriter<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self.cancel.is_cancelled() {
            return Err(std::io::Error::other("Conversion cancelled"));
        }
        if bytes.len() as u64 > self.limit - self.written {
            self.exceeded = true;
            return Err(std::io::Error::other("Output limit exceeded"));
        }
        let count = self.inner.write(bytes)?;
        self.written += count as u64;
        Ok(count)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}
