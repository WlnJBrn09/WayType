//! Native file dialogs off the UI thread: the editor keeps painting while a picker is open,
//! and a missing or slow desktop portal can never freeze the window.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, TryRecvError};

use crate::actions::Fmt;

/// What to do after a save that needed a file name.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AfterSave {
    Nothing,
    Home,
    Quit,
}

pub enum Purpose {
    Open,
    SaveAs(AfterSave),
    Download(Fmt),
    PrintPdf(Vec<u8>),
    InsertImage { t: f64, replace: bool },
    WatermarkImage,
}

pub struct Pending {
    rx: Receiver<Option<PathBuf>>,
    pub purpose: Purpose,
}

pub fn spawn(dialog: rfd::FileDialog, save: bool, purpose: Purpose, ctx: &egui::Context) -> Pending {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        // debug test hook: the file named by WAYTYPE_PICK holds the path to answer with
        #[cfg(debug_assertions)]
        if let Some(p) = std::env::var_os("WAYTYPE_PICK").and_then(|f| std::fs::read_to_string(f).ok()) {
            let _ = tx.send(Some(PathBuf::from(p.trim())).filter(|p| !p.as_os_str().is_empty()));
            ctx.request_repaint();
            return;
        }
        let r = if save { dialog.save_file() } else { dialog.pick_file() };
        let _ = tx.send(r);
        ctx.request_repaint();
    });
    Pending { rx, purpose }
}

impl Pending {
    /// `Some(result)` once the dialog has closed (`Some(None)` = cancelled).
    pub fn poll(&self) -> Option<Option<PathBuf>> {
        match self.rx.try_recv() {
            Ok(r) => Some(r),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(None),
        }
    }
}

/// Give a chosen save path the expected extension when the user typed none.
pub fn with_ext(p: PathBuf, ext: &str) -> PathBuf {
    if p.extension().is_none() {
        p.with_extension(ext)
    } else {
        p
    }
}
