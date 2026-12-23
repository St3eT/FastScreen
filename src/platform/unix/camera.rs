//! Cameras. Not here yet, so none is offered.

use crate::recorder::Res;
use crate::screenshot::Image;

pub const AVAILABLE: bool = false;

/// Never made here.
pub struct Camera(());

pub struct Switch(());

impl Switch {
    pub fn off(self) {}
}

pub fn cameras() -> Vec<(String, String)> {
    Vec::new()
}

impl Camera {
    pub fn open(_: &str) -> Res<Camera> {
        Err("not available on this system".into())
    }

    pub fn switch(&self) -> Switch {
        Switch(())
    }

    pub fn read(&mut self) -> Res<Image> {
        Err("not available on this system".into())
    }
}
