//! Independent format families. Empty families deliberately advertise no routes.
pub mod archives;
pub mod audio;
pub mod data;
pub mod documents;
pub mod images;
pub mod video;

use std::io::Write;

use crate::inspection::ContentKind;
use crate::{CancellationToken, Capability, EngineError};

pub(crate) struct Converter {
    pub id: &'static str,
    pub input_mime: &'static str,
    pub output_mime: &'static str,
    pub accepts: fn(ContentKind) -> bool,
    pub run: fn(&[u8], &mut dyn Write, &CancellationToken) -> Result<(), EngineError>,
}

impl Converter {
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
