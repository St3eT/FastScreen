//! Reading finished videos. Not possible here yet, so the editor is hidden.

use std::path::Path;

use crate::clip::Progress;
use crate::recorder::Res;
use crate::screenshot::Image;

pub const AVAILABLE: bool = false;

/// Never made here.
pub struct Reader(());
pub struct Shot(());

fn missing<T>() -> Res<T> {
    Err("not available on this system".into())
}

impl Reader {
    pub fn open(_: &Path) -> Res<Reader> {
        missing()
    }

    pub fn size(&self) -> (u32, u32) {
        (1, 1)
    }

    pub fn length(&self) -> i64 {
        1
    }

    pub fn frame_length(&self) -> i64 {
        1
    }

    pub fn seek(&mut self, _: i64) -> Res<()> {
        missing()
    }

    pub fn read(&mut self) -> Res<Option<Shot>> {
        missing()
    }
}

impl Shot {
    pub fn at(&self) -> i64 {
        1
    }

    pub fn image(&self) -> Res<Image> {
        missing()
    }
}

pub fn cut(_: &Path, _: &Path, _: (i64, i64), _: &Progress) -> Res<()> {
    missing()
}
