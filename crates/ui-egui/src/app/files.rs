use crate::services::SaveIntent;
use super::{Json, Notice, NoticeKind, OpenWindow, SaveRequest, SheetApp, clean_error, json};

impl SheetApp {
    /// Whether opens arrive as bytes (web / ACowork) rather than filesystem paths.
    fn web_opens(&self) -> bool {
        self.services.inbox.is_some() || self.services.download.is_some() || cfg!(target_arch = "wasm32")
    }

    /// Hands the workbook to whatever serves the page, as a Save (`intent`) or a Save As.
    ///
    /// The bytes a web client saves are the same in both cases; `intent` is what tells a host
    /// that stores documents whether to write the open document back or to ask where the new
    /// file goes. No file is written here: a web build has no file system, and this is the only
    /// way a save can reach it.
    pub(crate) fn hand_over(&mut self, intent: SaveIntent) -> Result<Json, String> {
        let r = self.run("file.saveBytes", json!({"format": "xlsx"}))?;
        let bytes = r
            .get("base64")
            .and_then(Json::as_str)
            .and_then(gridcraft_engine::io::base64_decode)
            .ok_or_else(|| "the workbook could not be written".to_string())?;
        let name = r.get("name").and_then(Json::as_str).unwrap_or("Book.xlsx").to_string();
        self.remember_web_bytes(&name, &bytes);
        if let Some(dl) = &self.services.download {
            dl(&name, &bytes, intent);
        }
        Ok(r)
    }

    /// Save for a hosted web client: `Some` when the page's host stores the files this app
    /// saves, so `file.save` becomes a hand-over instead of an engine write that cannot work
    /// there. `None` leaves Save to the engine — native, or a plain browser download, where the
    /// user is the one choosing a file name.
    pub(crate) fn save_to_web(&mut self) -> Option<Result<Json, String>> {
        if !self.services.host_files || self.services.pick_save.is_some() || self.services.download.is_none() {
            return None;
        }
        Some(self.hand_over(SaveIntent::Save))
    }

    /// Keep `bytes` for a later Recent reopen under `path` (and its file name) on the web.
    pub(crate) fn remember_web_bytes(&mut self, path: &str, bytes: impl AsRef<[u8]>) {
        if !self.web_opens() {
            return;
        }
        let bytes: std::sync::Arc<[u8]> = std::sync::Arc::from(bytes.as_ref());
        self.web_bytes.insert(path.to_string(), bytes.clone());
        if let Some(name) = std::path::Path::new(path).file_name().and_then(|n| n.to_str())
            && name != path
        {
            self.web_bytes.insert(name.to_string(), bytes);
        }
        if self.web_bytes.len() > 40 {
            let keep: std::collections::HashSet<&str> = self
                .ui
                .recent
                .iter()
                .flat_map(|p| {
                    let name = std::path::Path::new(p).file_name().and_then(|n| n.to_str());
                    std::iter::once(p.as_str()).chain(name)
                })
                .chain(std::iter::once(path))
                .chain(std::path::Path::new(path).file_name().and_then(|n| n.to_str()))
                .collect();
            self.web_bytes.retain(|k, _| keep.contains(k.as_str()));
        }
    }

    /// The host's own name for the file it just stored.
    ///
    /// A Save As renames the document in the host (and a library may de-duplicate
    /// the name), so the app's idea of the file has to follow. The title bar reads
    /// [`gridcraft_engine::Document::display_title`], which prefers the path's file
    /// name over the title — hence both are set, not just the title.
    pub fn apply_host_name(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let Some(doc) = self.session.active() else { return };
        if doc.display_title() == name {
            return;
        }
        // On the web the bytes are reachable by path (Recent, and a reopen): keep
        // them under the name the host will use from now on, or the next open of
        // this document would not find them.
        let bytes = doc.path.as_deref().and_then(|path| self.web_bytes_for(path));
        if let Some(doc) = self.session.active_mut() {
            doc.path = Some(name.to_string());
            doc.title = name.to_string();
        }
        if let Some(bytes) = bytes {
            self.remember_web_bytes(name, bytes.as_ref());
        }
    }

    fn web_bytes_for(&self, path: &str) -> Option<std::sync::Arc<[u8]>> {
        self.web_bytes.get(path).cloned().or_else(|| {
            std::path::Path::new(path).file_name().and_then(|n| n.to_str()).and_then(|name| self.web_bytes.get(name).cloned())
        })
    }

    pub fn open_path(&mut self, path: &str) {
        let open = if self.web_opens() {
            if self.session.documents().iter().any(|d| d.path.as_deref() == Some(path)) {
                json!({"path": path})
            } else if let Some(bytes) = self.web_bytes_for(path) {
                json!({
                    "path": path,
                    "name": path,
                    "base64": gridcraft_engine::io::base64_encode(bytes.as_ref()),
                })
            } else {
                self.message = Some(("GridCraft".into(), format!("{path}: on the web, open this file again from File › Open")));
                self.after_engine();
                return;
            }
        } else {
            json!({"path": path})
        };
        match self.run("file.open", open) {
            Ok(r) => self.after_open(Some(path), &r),
            // A password-protected workbook: ask for the password; the dialog opens it.
            Err(e) if e.contains(gridcraft_engine::io::PASSWORD_REQUIRED) => self.open_dialog("openPassword", json!({"path": path})),
            Err(e) if e.contains(gridcraft_engine::io::MODIFY_PASSWORD_REQUIRED) => {
                self.open_dialog("openPassword", json!({"path": path, "modify": true}))
            }
            Err(e) => self.message = Some(("GridCraft".into(), clean_error(&e))),
        }
        self.after_engine();
    }

    /// What follows a successful `file.open`: the workbook shows (not the Backstage), the Recent
    /// list (for a file on disk) and the open warnings notice. Shared by File › Open, the
    /// password dialog and the control channel.
    pub fn after_open(&mut self, path: Option<&str>, r: &Json) {
        self.backstage = None;
        if let Some(path) = path {
            self.ui.recent.retain(|p| p != path);
            self.ui.recent.insert(0, path.to_string());
            self.ui.recent.truncate(20);
        }
        self.show_open_warnings(r);
    }

    /// Turns the `warnings` a `file.open` result carries into an info-bar notice, choosing the
    /// most important one (a preserved VBA project outranks, say, a skipped optional part).
    /// Kept deliberately generic: any open-time warning can reach the user this way.
    pub fn show_open_warnings(&mut self, r: &Json) {
        // The opened workbook's window shows them, however it was opened (a script may have run
        // `file.open` on the session directly).
        self.follow_active_window();
        let Some(list) = r.get("warnings").and_then(Json::as_array) else {
            self.notice = None;
            return;
        };
        let msgs: Vec<&str> = list.iter().filter_map(Json::as_str).collect();
        if msgs.is_empty() {
            // A clean open clears any notice left over from the previous document.
            self.notice = None;
            return;
        }
        let vba: Vec<&str> = msgs.iter().copied().filter(|m| m.to_lowercase().contains("macro") || m.contains("VBA")).collect();
        if !vba.is_empty() {
            // The reader says "dropped" when the VBA project was missing or unreadable; never promise to keep it then.
            let dropped = vba.iter().any(|m| m.contains("dropped"));
            let text = if dropped {
                "This workbook's VBA macros could not be loaded and were dropped, so they will not be in the saved file. Keep the original file."
            } else {
                "This workbook contains VBA macros. GridCraft keeps them when you save as .xlsm, but does not run them."
            };
            self.notice = Some(Notice { text: text.into(), kind: NoticeKind::Warning, action: Some(("What this means".into(), "macros".into())) });
        } else {
            let text = if msgs.len() == 1 {
                msgs[0].to_string()
            } else {
                format!("{} items in this file were handled differently. First: {}", msgs.len(), msgs[0])
            };
            self.notice = Some(Notice { text, kind: NoticeKind::Info, action: None });
        }
    }

    /// The open windows in order, for the Switch Windows lists.
    pub fn open_windows(&self) -> Vec<OpenWindow> {
        let active = self.session.active_window();
        self.session
            .windows()
            .iter()
            .filter_map(|w| {
                let d = self.session.documents().iter().find(|d| d.uid == w.doc_uid)?;
                let title = self.session.window_title(w.id)?;
                Some(OpenWindow { window: w.id, doc: d.uid, title, dirty: d.is_dirty(), active: active == Some(w.id) })
            })
            .collect()
    }

    /// Installs font files that arrived asynchronously (Add Font… on the web).
    pub(super) fn poll_async_fonts(&mut self) {
        let arrived: Vec<(String, Vec<u8>)> = self
            .services
            .font_inbox
            .as_ref()
            .map(|i| std::mem::take(&mut *i.lock().unwrap_or_else(std::sync::PoisonError::into_inner)))
            .unwrap_or_default();
        for (name, bytes) in arrived {
            let b64 = gridcraft_engine::io::base64_encode(&bytes);
            match self.run("font.add", json!({"name": &name, "data": &b64})) {
                Ok(_) => {}
                Err(e) => self.message = Some(("GridCraft".into(), clean_error(&e))),
            }
            self.after_engine();
        }
    }

    /// Opens files that arrived asynchronously (web file picker, dropped files).
    pub(super) fn poll_async_opens(&mut self) {
        let arrived: Vec<(String, Vec<u8>)> = self
            .services
            .inbox
            .as_ref()
            .map(|i| std::mem::take(&mut *i.lock().unwrap_or_else(std::sync::PoisonError::into_inner)))
            .unwrap_or_default();
        for (name, bytes) in arrived {
            self.remember_web_bytes(&name, &bytes);
            let b64 = gridcraft_engine::io::base64_encode(&bytes);
            match self.run("file.open", json!({"path": &name, "name": &name, "base64": &b64})) {
                // A file picked from File › Open (web) arrives here: show it, not the Backstage.
                Ok(r) => self.after_open(Some(&name), &r),
                Err(e) if e.contains(gridcraft_engine::io::PASSWORD_REQUIRED) => {
                    self.backstage = None;
                    self.open_dialog("openPassword", json!({"name": name, "base64": b64}));
                }
                Err(e) if e.contains(gridcraft_engine::io::MODIFY_PASSWORD_REQUIRED) => {
                    self.backstage = None;
                    self.open_dialog("openPassword", json!({"name": name, "base64": b64, "modify": true}));
                }
                Err(e) => self.message = Some(("GridCraft".into(), clean_error(&e))),
            }
            self.after_engine();
        }
    }

    /// AutoSave: save workbooks that have a file shortly after they change. This decision lives in
    /// `logic` so a hidden or logic-only frame still saves; the monotonic timestamp check keeps a
    /// forced hidden UI pass from saving the same change twice.
    pub(super) fn autosave(&mut self, ctx: &egui::Context) {
        let dirty_xlsx = self.session.active().is_some_and(|d| d.is_dirty() && d.path.as_deref().is_some_and(|p| p.ends_with(".xlsx")));
        // A workbook saved since an agent changed it is the person's again.
        #[cfg(not(target_arch = "wasm32"))]
        {
            let session = &self.session;
            self.agent_changed.retain(|uid, _| session.documents().iter().any(|d| d.uid == *uid && d.is_dirty()));
        }
        if !(self.ui.autosave && dirty_xlsx) {
            self.end_autosave_hold();
        }
        let now = crate::monotonic_ms();
        let autosave_due =
            self.ui.autosave && self.editor.is_none() && self.text_box_editor.is_none() && now - self.grid.last_autosave > 2000.0 && dirty_xlsx;
        if autosave_due {
            self.grid.last_autosave = now;
            // AutoSave never drops something on its own: it waits for a Save, which asks.
            let losses = self.save_losses_to_ask(&SaveRequest::Command { id: "file.save".into(), params: json!({}) });
            if !losses.is_empty() {
                let uid = self.session.active().map(|d| d.uid).unwrap_or_default();
                if self.held_losses.get(&uid) != Some(&losses) {
                    let text = format!("AutoSave is on hold for this workbook. {}", losses.messages().join(" "));
                    self.notice = Some(Notice { text, kind: NoticeKind::Warning, action: Some(("Save…".into(), "saveLoss".into())) });
                    self.held_losses.insert(uid, losses);
                }
                return;
            }
            self.end_autosave_hold();
            self.store_view_state();
            // Changes an agent made are saved only inside its folders (an agent's edit to a workbook
            // the person opened elsewhere waits for the person's own Save).
            #[cfg(not(target_arch = "wasm32"))]
            {
                let roots = self.session.active().and_then(|d| self.agent_changed.get(&d.uid).cloned());
                let session = &mut self.session;
                let _ = gridcraft_engine::file_access::confine(roots.as_ref(), || session.run("file.save", json!({})));
            }
            #[cfg(target_arch = "wasm32")]
            let _ = self.session.run("file.save", json!({}));
        } else if self.ui.autosave && dirty_xlsx {
            // Keep checking even when no input arrives while the window is hidden.
            ctx.request_repaint_after(std::time::Duration::from_secs(2));
        }
    }

    /// AutoSave's hold on the active workbook lasts while AutoSave is on and the workbook has
    /// changes whose loss wasn't agreed to. When it ends, so does its notice (another notice stays),
    /// and a later hold is said again.
    fn end_autosave_hold(&mut self) {
        let Some(uid) = self.session.active().map(|d| d.uid) else { return };
        if self.held_losses.remove(&uid).is_some()
            && self.notice.as_ref().is_some_and(|n| n.action.as_ref().is_some_and(|(_, dialog)| dialog == "saveLoss"))
        {
            self.notice = None;
        }
    }

    /// Flip AutoSave (title-bar switch / Options ▸ Save). Persisted with the other UI
    /// preferences, so it stays as the user left it across restarts (#1901).
    pub fn toggle_autosave(&mut self) {
        self.ui.autosave = !self.ui.autosave;
    }
}
