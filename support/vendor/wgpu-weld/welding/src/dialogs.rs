// SPDX-License-Identifier: MPL-2.0
// Roves change (see ROVES_PATCHES.md): JavaScript and file dialogs answered by the host.

//! JavaScript dialogs (`alert`, `confirm`, `prompt`, `beforeunload`) and file
//! choosers (`<input type=file>`, the File System Access pickers).
//!
//! A windowless browser has no parent window, so CEF's default dialogs cannot
//! run: `CefJavaScriptDialogManager::CanUseChromeDialogs` logs "Default dialog
//! implementation requires a parent window handle; canceling the JS dialog"
//! and the page sees `alert` return at once, `confirm` false and `prompt`
//! null. With `handle_dialogs` on, `welding` reports each dialog as a
//! [`crate::NavigationEvent`] and holds CEF's callback until the host answers
//! with [`crate::CefSurfaceProducer::answer_js_dialog`] or
//! [`crate::CefSurfaceProducer::answer_file_dialog`]. Both callbacks are
//! reference-counted and documented as answerable later.
//!
//! Off by default, like permissions and auth: an unanswered dialog blocks the
//! page's JavaScript (a JS dialog) or its file input forever. Left off,
//! `welding` returns CEF's default handling, which is the behaviour above.

#[cfg(feature = "cef-runtime")]
use std::collections::HashMap;
use std::sync::Mutex;

/// Identifies one dialog until it is answered.
pub type DialogId = u32;

/// Which JavaScript dialog the page opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JsDialogKind {
    Alert,
    Confirm,
    Prompt,
    /// `beforeunload`: the page asks to confirm leaving. `is_reload` tells a
    /// reload from closing or navigating away.
    BeforeUnload { is_reload: bool },
}

/// What a file chooser lets the user pick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileDialogMode {
    Open,
    OpenMultiple,
    OpenFolder,
    Save,
}

#[cfg(feature = "cef-runtime")]
pub(crate) enum Pending {
    Js(cef::JsdialogCallback),
    File(cef::FileDialogCallback),
}

#[derive(Default)]
pub(crate) struct Dialogs {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    next_id: DialogId,
    enabled: bool,
    #[cfg(feature = "cef-runtime")]
    pending: HashMap<DialogId, Pending>,
}

impl Dialogs {
    pub(crate) fn set_enabled(&self, enabled: bool) {
        self.inner.lock().unwrap().enabled = enabled;
    }

    pub(crate) fn is_enabled(&self) -> bool {
        self.inner.lock().unwrap().enabled
    }

    pub(crate) fn next_id(&self) -> DialogId {
        let mut inner = self.inner.lock().unwrap();
        inner.next_id = inner.next_id.wrapping_add(1);
        if inner.next_id == 0 {
            inner.next_id = 1;
        }
        inner.next_id
    }

    #[cfg(feature = "cef-runtime")]
    pub(crate) fn hold(&self, id: DialogId, pending: Pending) {
        self.inner.lock().unwrap().pending.insert(id, pending);
    }

    #[cfg(feature = "cef-runtime")]
    pub(crate) fn take(&self, id: DialogId) -> Option<Pending> {
        self.inner.lock().unwrap().pending.remove(&id)
    }

    /// CEF dropped its pending dialogs (`OnResetDialogState`, e.g. the
    /// renderer went away): forget the callbacks so the host's late answer is
    /// an error rather than a call into a dead dialog.
    #[cfg(feature = "cef-runtime")]
    pub(crate) fn reset_js(&self) {
        self.inner
            .lock()
            .unwrap()
            .pending
            .retain(|_, pending| !matches!(pending, Pending::Js(_)));
    }
}

/// CEF's `cef_jsdialog_type_t` as a [`JsDialogKind`].
#[cfg(feature = "cef-runtime")]
pub(crate) fn js_kind(dialog_type: &cef::JsdialogType) -> JsDialogKind {
    use cef::sys::cef_jsdialog_type_t as T;
    match *dialog_type.as_ref() {
        T::JSDIALOGTYPE_CONFIRM => JsDialogKind::Confirm,
        T::JSDIALOGTYPE_PROMPT => JsDialogKind::Prompt,
        _ => JsDialogKind::Alert,
    }
}

/// CEF's `cef_file_dialog_mode_t` as a [`FileDialogMode`].
#[cfg(feature = "cef-runtime")]
pub(crate) fn file_mode(mode: &cef::FileDialogMode) -> FileDialogMode {
    use cef::sys::cef_file_dialog_mode_t as M;
    match *mode.as_ref() {
        M::FILE_DIALOG_OPEN_MULTIPLE => FileDialogMode::OpenMultiple,
        M::FILE_DIALOG_OPEN_FOLDER => FileDialogMode::OpenFolder,
        M::FILE_DIALOG_SAVE => FileDialogMode::Save,
        _ => FileDialogMode::Open,
    }
}

/// A CEF string list as owned strings. The list CEF passes is borrowed, and so
/// is its clone: iterating the clone reads the strings without freeing CEF's
/// list.
#[cfg(feature = "cef-runtime")]
pub(crate) fn strings(list: Option<&mut cef::CefStringList>) -> Vec<String> {
    list.map(|list| list.clone().into_iter().collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_never_zero() {
        let dialogs = Dialogs::default();
        let a = dialogs.next_id();
        let b = dialogs.next_id();
        assert_ne!(a, 0);
        assert_ne!(a, b);
    }

    #[test]
    fn answering_is_off_until_the_host_asks_for_it() {
        let dialogs = Dialogs::default();
        assert!(!dialogs.is_enabled());
        dialogs.set_enabled(true);
        assert!(dialogs.is_enabled());
    }
}

/// The CEF handlers, shared by the three platform producers.
#[cfg(feature = "cef-runtime")]
pub(crate) mod handlers {
    use std::sync::Arc;

    use cef::*;

    use super::{Dialogs, Pending};
    use crate::surface::{CefSurfaceEvent, NavigationEvent, WebEventQueue};

    wrap_jsdialog_handler! {
        pub(crate) struct WeldJsDialogHandler {
            events: Arc<WebEventQueue>,
            dialogs: Arc<Dialogs>,
        }

        impl JsdialogHandler {
            fn on_jsdialog(
                &self,
                _browser: Option<&mut Browser>,
                origin_url: Option<&CefString>,
                dialog_type: JsdialogType,
                message_text: Option<&CefString>,
                default_prompt_text: Option<&CefString>,
                callback: Option<&mut JsdialogCallback>,
                _suppress_message: Option<&mut ::std::os::raw::c_int>,
            ) -> ::std::os::raw::c_int {
                if !self.dialogs.is_enabled() {
                    return 0;
                }
                let Some(callback) = callback else { return 0 };
                let id = self.dialogs.next_id();
                self.dialogs.hold(id, Pending::Js(callback.clone()));
                self.events.push(CefSurfaceEvent::Navigation(
                    NavigationEvent::JsDialogRequested {
                        id,
                        kind: super::js_kind(&dialog_type),
                        origin: origin_url.map(|s| s.to_string()).unwrap_or_default(),
                        message: message_text.map(|s| s.to_string()).unwrap_or_default(),
                        default_prompt: default_prompt_text
                            .map(|s| s.to_string())
                            .unwrap_or_default(),
                    },
                ));
                1
            }

            fn on_before_unload_dialog(
                &self,
                _browser: Option<&mut Browser>,
                message_text: Option<&CefString>,
                is_reload: ::std::os::raw::c_int,
                callback: Option<&mut JsdialogCallback>,
            ) -> ::std::os::raw::c_int {
                if !self.dialogs.is_enabled() {
                    return 0;
                }
                let Some(callback) = callback else { return 0 };
                let id = self.dialogs.next_id();
                self.dialogs.hold(id, Pending::Js(callback.clone()));
                self.events.push(CefSurfaceEvent::Navigation(
                    NavigationEvent::JsDialogRequested {
                        id,
                        kind: super::JsDialogKind::BeforeUnload {
                            is_reload: is_reload != 0,
                        },
                        origin: String::new(),
                        message: message_text.map(|s| s.to_string()).unwrap_or_default(),
                        default_prompt: String::new(),
                    },
                ));
                1
            }

            fn on_reset_dialog_state(&self, _browser: Option<&mut Browser>) {
                self.dialogs.reset_js();
            }
        }
    }

    impl WeldJsDialogHandler {
        pub(crate) fn build(events: Arc<WebEventQueue>, dialogs: Arc<Dialogs>) -> JsdialogHandler {
            Self::new(events, dialogs)
        }
    }

    wrap_dialog_handler! {
        pub(crate) struct WeldDialogHandler {
            events: Arc<WebEventQueue>,
            dialogs: Arc<Dialogs>,
        }

        impl DialogHandler {
            fn on_file_dialog(
                &self,
                _browser: Option<&mut Browser>,
                mode: FileDialogMode,
                title: Option<&CefString>,
                default_file_path: Option<&CefString>,
                accept_filters: Option<&mut CefStringList>,
                _accept_extensions: Option<&mut CefStringList>,
                _accept_descriptions: Option<&mut CefStringList>,
                callback: Option<&mut FileDialogCallback>,
            ) -> ::std::os::raw::c_int {
                if !self.dialogs.is_enabled() {
                    return 0;
                }
                let Some(callback) = callback else { return 0 };
                let id = self.dialogs.next_id();
                self.dialogs.hold(id, Pending::File(callback.clone()));
                self.events.push(CefSurfaceEvent::Navigation(
                    NavigationEvent::FileDialogRequested {
                        id,
                        mode: super::file_mode(&mode),
                        title: title.map(|s| s.to_string()).unwrap_or_default(),
                        default_path: default_file_path
                            .map(|s| s.to_string())
                            .unwrap_or_default(),
                        accept_filters: super::strings(accept_filters),
                    },
                ));
                1
            }
        }
    }

    impl WeldDialogHandler {
        pub(crate) fn build(events: Arc<WebEventQueue>, dialogs: Arc<Dialogs>) -> DialogHandler {
            Self::new(events, dialogs)
        }
    }

    /// [`crate::CefSurfaceProducer::answer_js_dialog`] for every producer.
    pub(crate) fn answer_js(
        dialogs: &Dialogs,
        id: super::DialogId,
        accepted: bool,
        user_input: &str,
    ) -> Result<(), crate::WeldError> {
        match dialogs.take(id) {
            Some(Pending::Js(callback)) => {
                let input = CefString::from(user_input);
                callback.cont(i32::from(accepted), Some(&input));
                Ok(())
            },
            Some(pending @ Pending::File(_)) => {
                dialogs.hold(id, pending);
                Err(crate::WeldError::PlatformUnsupported(
                    "that id is a file dialog, not a JavaScript dialog",
                ))
            },
            None => Err(crate::WeldError::PlatformUnsupported(
                "no JavaScript dialog is waiting on that id",
            )),
        }
    }

    /// [`crate::CefSurfaceProducer::answer_file_dialog`] for every producer.
    pub(crate) fn answer_file(
        dialogs: &Dialogs,
        id: super::DialogId,
        paths: Option<&[std::path::PathBuf]>,
    ) -> Result<(), crate::WeldError> {
        match dialogs.take(id) {
            Some(Pending::File(callback)) => {
                match paths.filter(|paths| !paths.is_empty()) {
                    Some(paths) => {
                        let mut list = CefStringList::new();
                        for path in paths {
                            list.append(&path.to_string_lossy());
                        }
                        callback.cont(Some(&mut list));
                    },
                    None => callback.cancel(),
                }
                Ok(())
            },
            Some(pending @ Pending::Js(_)) => {
                dialogs.hold(id, pending);
                Err(crate::WeldError::PlatformUnsupported(
                    "that id is a JavaScript dialog, not a file dialog",
                ))
            },
            None => Err(crate::WeldError::PlatformUnsupported(
                "no file dialog is waiting on that id",
            )),
        }
    }
}
