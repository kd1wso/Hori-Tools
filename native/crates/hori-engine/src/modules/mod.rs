//! Independent format families. Empty families deliberately advertise no routes.
pub mod archives;
pub mod audio;
pub mod data;
pub mod documents;
pub mod images;
pub mod video;

use std::io::Write;

use crate::inspection::ContentKind;
use crate::{CancellationToken, Capability, EngineError, ErrorCode};

pub(crate) struct Converter {
    pub id: &'static str,
    pub input_mime: &'static str,
    pub output_mime: &'static str,
    pub accepts: fn(ContentKind) -> bool,
    pub run: fn(&[u8], &mut dyn Write, &CancellationToken) -> Result<(), EngineError>,
}

impl Converter {
    /// Validate the bytes read back from disk against the converter's exact
    /// deterministic serialization. Comparison writes allocate no output buffer.
    pub fn validate(
        &self,
        input: &[u8],
        actual: &[u8],
        cancel: &CancellationToken,
    ) -> Result<(), EngineError> {
        cancel.check()?;
        let mut comparison = ComparisonWriter {
            actual,
            position: 0,
            cancel,
        };
        let result = (self.run)(input, &mut comparison, cancel);
        cancel.check()?;
        if result.is_err() || comparison.position != actual.len() {
            return Err(EngineError::new(
                ErrorCode::InvalidOutput,
                "Output does not match validated conversion",
            ));
        }
        Ok(())
    }

    pub fn capability(&self) -> Capability {
        Capability {
            id: self.id.into(),
            input_mime: self.input_mime.into(),
            output_mime: self.output_mime.into(),
        }
    }
}

pub(crate) fn registry() -> Vec<Converter> {
    let mut routes = Vec::new();
    routes.extend(documents::converters());
    routes.extend(images::converters());
    routes.extend(audio::converters());
    routes.extend(video::converters());
    routes.extend(archives::converters());
    routes.extend(data::converters());
    routes
}

struct ComparisonWriter<'a> {
    actual: &'a [u8],
    position: usize,
    cancel: &'a CancellationToken,
}

impl Write for ComparisonWriter<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self.cancel.is_cancelled() {
            return Err(std::io::Error::other("Validation cancelled"));
        }
        let end = self.position.saturating_add(bytes.len());
        if self.actual.get(self.position..end) != Some(bytes) {
            return Err(std::io::Error::other("Output mismatch"));
        }
        self.position = end;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
