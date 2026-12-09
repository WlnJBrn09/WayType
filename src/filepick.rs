//! Native file dialogs off the UI thread: the editor keeps painting while a picker is open,
//! and a missing or slow desktop portal can never freeze the window.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, TryRecvError};

use crate::actions::Fmt;

/// What to do once the current document is saved (or its changes were discarded).
#[derive(Clone, Debug)]
pub enum AfterSave {
    Nothing,
    Home,
    Quit,
    /// Replace the current document with a file.
    Open(PathBuf),
    /// Replace the current document with a new one.
    NewDoc(Box<crate::model::Document>),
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

/// Give a chosen save path the expected extension unless it already has it
/// ("notes.txt" saved as Word becomes "notes.txt.docx", never a mislabelled file).
pub fn with_ext(p: PathBuf, ext: &str) -> PathBuf {
    let has = p.extension().map(|e| e.to_string_lossy().eq_ignore_ascii_case(ext)).unwrap_or(false);
    if has {
        return p;
    }
    let mut s = p.into_os_string();
    s.push(".");
    s.push(ext);
    PathBuf::from(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ext() {
        assert_eq!(with_ext("a/notes".into(), "docx"), PathBuf::from("a/notes.docx"));
        assert_eq!(with_ext("a/notes.DOCX".into(), "docx"), PathBuf::from("a/notes.DOCX"));
        assert_eq!(with_ext("a/draft.v2".into(), "docx"), PathBuf::from("a/draft.v2.docx"));
        assert_eq!(with_ext("a/notes.txt".into(), "docx"), PathBuf::from("a/notes.txt.docx"));
    }
}
