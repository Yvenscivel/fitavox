//! Asks GNOME (through the ScreenCast desktop portal) for a screen or
//! window stream. GNOME shows its own dialog to pick what to share.

use crate::i18n::tr;
use std::{os::fd::OwnedFd, rc::Rc};

use anyhow::{Result, anyhow};
use ashpd::{
    WindowIdentifier,
    desktop::{
        PersistMode, ResponseError, Session,
        screencast::{CursorMode, Screencast, SelectSourcesOptions, SourceType},
    },
};
use futures_util::StreamExt;
use gtk::{glib, prelude::*};

pub struct ScreenStream {
    pub fd: OwnedFd,
    pub node_id: u32,
    /// Position of the shared monitor in the desktop layout (logical pixels).
    pub position: Option<(i32, i32)>,
    pub restore_token: Option<String>,
    pub portal: PortalSession,
}

struct SessionInner {
    _proxy: Screencast,
    session: Session<Screencast>,
}

/// Keeps the screencast alive; dropping or closing it ends the stream.
#[derive(Clone)]
pub struct PortalSession(Rc<SessionInner>);

impl PortalSession {
    pub fn close(&self) {
        let inner = self.0.clone();
        glib::spawn_future_local(async move {
            let _ = inner.session.close().await;
        });
    }

    /// Calls `f` once if the screencast is ended from outside the app
    /// (for example the stop button in the GNOME top bar).
    pub fn connect_closed(&self, f: impl FnOnce() + 'static) {
        let inner = self.0.clone();
        glib::spawn_future_local(async move {
            if let Ok(mut stream) = inner.session.receive_closed().await
                && stream.next().await.is_some()
            {
                f();
            }
        });
    }
}

pub struct Request {
    pub window_mode: bool,
    pub show_cursor: bool,
    pub restore_token: Option<String>,
    pub remember: bool,
}

/// Returns `Ok(None)` when the person cancels GNOME's dialog.
pub async fn request_stream(
    parent: Option<&gtk::Window>,
    req: Request,
) -> Result<Option<ScreenStream>> {
    let proxy = Screencast::new()
        .await
        .map_err(|e| anyhow!("{}: {e}", tr("O portal de captura de tela não respondeu")))?;
    let session = proxy.create_session(Default::default()).await?;

    let available = proxy.available_cursor_modes().await.unwrap_or(CursorMode::HIDDEN);
    let cursor = if req.show_cursor && available.contains(CursorMode::EMBEDDED) {
        CursorMode::EMBEDDED
    } else {
        CursorMode::HIDDEN
    };
    let sources = if req.window_mode { SourceType::WINDOW } else { SourceType::MONITOR };
    let remember = req.remember && !req.window_mode;

    let mut options = SelectSourcesOptions::default()
        .set_cursor_mode(cursor)
        .set_sources(sources)
        .set_multiple(false)
        .set_persist_mode(if remember { PersistMode::ExplicitlyRevoked } else { PersistMode::DoNot });
    if remember && let Some(token) = req.restore_token.as_deref() {
        options = options.set_restore_token(token);
    }
    proxy.select_sources(&session, options).await?;

    let identifier = match parent {
        Some(window) => WindowIdentifier::from_native(window).await,
        None => None,
    };
    let response = proxy
        .start(&session, identifier.as_ref(), Default::default())
        .await?
        .response();
    drop(identifier);

    let streams = match response {
        Ok(s) => s,
        Err(ashpd::Error::Response(ResponseError::Cancelled)) => {
            let _ = session.close().await;
            return Ok(None);
        }
        Err(e) => {
            let _ = session.close().await;
            return Err(anyhow!("{}: {e}", tr("GNOME recusou a captura de tela")));
        }
    };

    let Some(stream) = streams.streams().first() else {
        let _ = session.close().await;
        return Err(anyhow!(tr("Nenhuma tela foi escolhida")));
    };
    let node_id = stream.pipe_wire_node_id();
    let position = stream.position();
    let restore_token = streams.restore_token().map(str::to_owned);

    let fd = proxy.open_pipe_wire_remote(&session, Default::default()).await?;

    Ok(Some(ScreenStream {
        fd,
        node_id,
        position,
        restore_token,
        portal: PortalSession(Rc::new(SessionInner { _proxy: proxy, session })),
    }))
}

/// The GDK monitor that matches the portal stream, so the area selector
/// opens on the right screen.
pub fn monitor_for(position: Option<(i32, i32)>) -> Option<gtk::gdk::Monitor> {
    let display = gtk::gdk::Display::default()?;
    let monitors = display.monitors();
    let all: Vec<gtk::gdk::Monitor> = (0..monitors.n_items())
        .filter_map(|i| monitors.item(i).and_downcast::<gtk::gdk::Monitor>())
        .collect();
    if let Some((x, y)) = position
        && let Some(m) = all.iter().find(|m| {
            let g = m.geometry();
            g.x() == x && g.y() == y
        })
    {
        return Some(m.clone());
    }
    all.into_iter().next()
}
