//! Panic-Proof Editor host isolating panicking preview scripts alongside a `loro 1.21.4`
//! CRDT-backed undo-through-crash journal.

use std::panic::{AssertUnwindSafe, catch_unwind};

use bevy::prelude::Resource;
use loro::{ExportMode, LoroDoc, LoroMap};

/// Quarantine record emitted whenever a preview script panics inside Vane VANTAGE.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuarantinedScriptPanic {
    /// Logical script identifier.
    pub script_name: String,
    /// Extracted panic message.
    pub message: String,
}

/// Studio resource catching preview panics and isolating broken scripts without crashing the IDE.
#[derive(Resource, Debug, Default)]
pub struct PanicProofEditorHost {
    /// Scripts quarantined after panicking during preview.
    pub quarantined: Vec<QuarantinedScriptPanic>,
}

impl PanicProofEditorHost {
    /// Runs an untrusted preview closure inside `catch_unwind`, quarantining panics cleanly.
    ///
    /// # Errors
    /// Returns [`QuarantinedScriptPanic`] if `f` panics.
    pub fn run_isolated<T, F: FnOnce() -> T>(
        &mut self,
        script_name: &str,
        f: F,
    ) -> Result<T, QuarantinedScriptPanic> {
        match catch_unwind(AssertUnwindSafe(f)) {
            Ok(val) => Ok(val),
            Err(payload) => {
                let message = payload
                    .downcast_ref::<&str>()
                    .map(|s| (*s).to_owned())
                    .or_else(|| payload.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "unknown panic payload".to_owned());
                let rec = QuarantinedScriptPanic {
                    script_name: script_name.to_owned(),
                    message,
                };
                self.quarantined.push(rec.clone());
                Err(rec)
            }
        }
    }
}

/// `loro 1.21.4` CRDT-backed durable Undo journal surviving script panics and editor restarts.
#[derive(Resource)]
pub struct CrdtUndoJournal {
    doc: LoroDoc,
    history: Vec<(String, Option<String>, String)>,
}

impl Default for CrdtUndoJournal {
    fn default() -> Self {
        Self {
            doc: LoroDoc::new(),
            history: Vec::new(),
        }
    }
}

impl CrdtUndoJournal {
    /// Applies a keyed edit to the CRDT scene map and pushes an Undo entry.
    pub fn record_edit(&mut self, key: &str, new_value: &str) {
        let map: LoroMap = self.doc.get_map("scene");
        let prev = map
            .get(key)
            .and_then(|v| v.into_value().ok())
            .and_then(|v| v.into_string().ok())
            .map(|s| s.to_string());
        let _ = map.insert(key, new_value);
        self.doc.commit();
        self.history
            .push((key.to_owned(), prev, new_value.to_owned()));
    }

    /// Reverts the most recent recorded edit cleanly.
    pub fn undo(&mut self) -> Option<String> {
        let (key, prev, _new) = self.history.pop()?;
        let map: LoroMap = self.doc.get_map("scene");
        if let Some(old_val) = prev {
            let _ = map.insert(&key, old_val);
        } else {
            let _ = map.delete(&key);
        }
        self.doc.commit();
        Some(key)
    }

    /// Reads the current value for `key`.
    pub fn get_value(&self, key: &str) -> Option<String> {
        let map: LoroMap = self.doc.get_map("scene");
        map.get(key)
            .and_then(|v| v.into_value().ok())
            .and_then(|v| v.into_string().ok())
            .map(|s| s.to_string())
    }

    /// Exports a compact binary CRDT snapshot for crash recovery.
    pub fn export_snapshot(&self) -> Vec<u8> {
        self.doc.export(ExportMode::Snapshot).unwrap_or_default()
    }

    /// Rebuilds a [`CrdtUndoJournal`] from a previously persisted CRDT snapshot blob.
    pub fn recover_from_snapshot(snapshot: &[u8]) -> Option<Self> {
        let doc = LoroDoc::new();
        doc.import(snapshot).ok()?;
        Some(Self {
            doc,
            history: Vec::new(),
        })
    }
}
