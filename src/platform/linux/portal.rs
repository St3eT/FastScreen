//! What Wayland gives programs only with the user's permission.

use std::fs;
use std::future::Future;
use std::os::fd::OwnedFd;
use std::path::PathBuf;

use ashpd::desktop::screencast::{CursorMode, Screencast, SelectSourcesOptions, SourceType, StartCastOptions};
use ashpd::desktop::screenshot::Screenshot;
use ashpd::desktop::settings::{ColorScheme, Settings};
use ashpd::desktop::{PersistMode, Session};
use futures_util::StreamExt;
use tokio::runtime::{Builder, Runtime};

use super::system;
use crate::recorder::Res;

pub fn is_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
}

fn runtime() -> std::io::Result<Runtime> {
    Builder::new_current_thread().enable_all().build()
}

fn wait<T>(f: impl Future<Output = ashpd::Result<T>>) -> Res<T> {
    Ok(runtime()?.block_on(f)?)
}

/// Calls `f` with whether the system is dark, now and after every change.
/// Never returns while the portal runs.
pub fn watch_theme(f: impl Fn(bool)) -> Res<()> {
    wait(async {
        let settings = Settings::new().await?;
        f(settings.color_scheme().await? == ColorScheme::PreferDark);
        let mut changes = std::pin::pin!(settings.receive_color_scheme_changed().await?);
        while let Some(c) = changes.next().await {
            f(c == ColorScheme::PreferDark);
        }
        Ok(())
    })
}

/// A PNG picture of all monitors.
pub fn screenshot() -> Res<Vec<u8>> {
    let uri = wait(async { Ok(Screenshot::request().interactive(false).modal(false).send().await?.response()?.uri().to_string()) })?;
    let path = path_of(&uri).ok_or("unexpected address of the screenshot")?;
    let png = fs::read(&path)?;
    // The portal leaves the picture behind.
    let _ = fs::remove_file(path);
    Ok(png)
}

fn path_of(uri: &str) -> Option<PathBuf> {
    let mut left = uri.strip_prefix("file://")?.bytes();
    let mut path = Vec::new();
    while let Some(b) = left.next() {
        path.push(if b == b'%' {
            let digits = [left.next()?, left.next()?];
            u8::from_str_radix(std::str::from_utf8(&digits).ok()?, 16).ok()?
        } else {
            b
        });
    }
    Some(PathBuf::from(String::from_utf8(path).ok()?))
}

/// Pictures of one monitor. They stop when this is dropped.
pub struct Cast {
    pub pipewire: OwnedFd,
    pub node: u32,
    _session: Session<Screencast>,
    _runtime: Runtime,
}

/// Remembers the permission, so the user is asked only once.
fn token_file() -> PathBuf {
    system::settings_file().with_file_name("screencast-permission")
}

pub fn cast(cursor: bool) -> Res<Cast> {
    let runtime = runtime()?;
    let token = fs::read_to_string(token_file()).ok();
    let (pipewire, node, session, token) = runtime.block_on(async {
        let portal = Screencast::new().await?;
        let session = portal.create_session(Default::default()).await?;
        let options = SelectSourcesOptions::default()
            .set_cursor_mode(if cursor { CursorMode::EMBEDDED } else { CursorMode::HIDDEN })
            .set_sources(SourceType::MONITOR)
            .set_multiple(false)
            .set_restore_token(token.as_deref())
            .set_persist_mode(PersistMode::ExplicitlyRevoked);
        portal.select_sources(&session, options).await?.response()?;
        let streams = portal.start(&session, None, StartCastOptions::default()).await?.response()?;
        let node = streams.streams().first().map(|s| s.pipe_wire_node_id());
        let fd = portal.open_pipe_wire_remote(&session, Default::default()).await?;
        ashpd::Result::Ok((fd, node, session, streams.restore_token().map(str::to_owned)))
    })?;
    if let Some(token) = token {
        let _ = fs::write(token_file(), token);
    }
    Ok(Cast { pipewire, node: node.ok_or("no monitor was chosen")?, _session: session, _runtime: runtime })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address_becomes_a_path() {
        assert_eq!(path_of("file:///home/a/Obr%C3%A1zky/a%20b.png"), Some("/home/a/Obrázky/a b.png".into()));
        assert_eq!(path_of("https://example.com/a.png"), None);
        assert_eq!(path_of("file:///a%2"), None);
    }
}
