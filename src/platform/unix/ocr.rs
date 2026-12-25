//! Reading text in pictures. Not here yet, so it is not offered.

use crate::platform::TextError;
use crate::screenshot::Image;

pub const AVAILABLE: bool = false;

pub fn read(_: &Image) -> Result<String, TextError> {
    Err(TextError::NoLanguage)
}
