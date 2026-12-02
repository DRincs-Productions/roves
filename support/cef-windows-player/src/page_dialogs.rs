//! The game's JavaScript dialogs (`alert`, `confirm`, `prompt`, `beforeunload`) and file
//! choosers (`<input type=file>`, `showOpenFilePicker`, `showSaveFilePicker`), shown by the
//! player with SDL3 (README "Page dialogs").
//!
//! The browser is windowless, so CEF has no parent window for its own dialogs: without this
//! module `alert` returns at once, `confirm` is false and `prompt` is null
//! (`CefJavaScriptDialogManager::CanUseChromeDialogs`). welding reports each dialog
//! (`CefSurfaceConfig::handle_dialogs`, `NavigationEvent::JsDialogRequested` /
//! `FileDialogRequested`) and holds CEF's callback until the player answers.
//!
//! Chromium (f2700724f59f) draws these dialogs itself in the browser window
//! (`components/javascript_dialogs/`, `ui/shell_dialogs/`); the player draws nothing over the
//! game and uses the platform's own boxes through SDL3 instead, which also gives the future
//! console ports one place to plug their own UI in.
//!
//! - JavaScript dialogs: `SDL_ShowMessageBox`, modal to the game window. The page's
//!   JavaScript is blocked until the answer anyway, so the blocking call costs no game frame.
//!   SDL's box has no text field: `prompt` answers OK with its default text (documented gap;
//!   an overlay with a text field drawn by the player is the planned follow-up).
//! - File choosers: SDL3's asynchronous dialogs. Their callback may run on another thread,
//!   so the result goes through a channel and is answered on the next loop turn. No filters
//!   and no start folder are passed: sdl3-rs 0.20 frees both before SDL reads them (fixed by
//!   vhspace/sdl3-rs#488, released in 0.22; TODO "sdl3 0.22").
//!
//! Platform-neutral: the macOS and Linux players compile this file through `#[path]`.

use std::{
    path::PathBuf,
    sync::mpsc::{Receiver, Sender, channel},
};

use sdl3::{
    dialog::{DialogCallback, show_open_file_dialog, show_open_folder_dialog, show_save_file_dialog},
    messagebox::{
        ButtonData, ClickedButton, MessageBoxButtonFlag, MessageBoxFlag, show_message_box,
    },
    video::Window,
};
use welding::{DialogId, FileDialogMode, JsDialogKind};

/// Button ids of the message box.
const ACCEPT: i32 = 1;
const CANCEL: i32 = 0;

/// What a JavaScript dialog shows: icon, title and the labels of the accept and (when it has
/// one) cancel buttons.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct JsDialogLook {
    pub(crate) warning: bool,
    pub(crate) title: &'static str,
    pub(crate) accept: &'static str,
    pub(crate) cancel: Option<&'static str>,
}

/// The look of each kind. `alert` has only OK, as in Chrome.
pub(crate) fn js_dialog_look(kind: JsDialogKind) -> JsDialogLook {
    match kind {
        JsDialogKind::Alert => JsDialogLook {
            warning: false,
            title: "",
            accept: "OK",
            cancel: None,
        },
        JsDialogKind::Confirm | JsDialogKind::Prompt => JsDialogLook {
            warning: false,
            title: "",
            accept: "OK",
            cancel: Some("Cancel"),
        },
        JsDialogKind::BeforeUnload { is_reload: _ } => JsDialogLook {
            warning: true,
            title: "Leave the game?",
            accept: "Leave",
            cancel: Some("Stay"),
        },
    }
}

/// The answer to a JavaScript dialog: accepted, and the text a `prompt` returns.
pub(crate) fn js_dialog_answer(
    kind: JsDialogKind,
    accepted: bool,
    default_prompt: &str,
) -> (bool, String) {
    match kind {
        JsDialogKind::Prompt if accepted => (true, default_prompt.to_owned()),
        // `alert` has one button: closing the box is also "OK".
        JsDialogKind::Alert => (true, String::new()),
        _ => (accepted, String::new()),
    }
}

/// Shows a JavaScript dialog modal to `window` and returns welding's answer
/// (`answer_js_dialog(id, accepted, text)`). Blocks until the player closes the box. A box
/// SDL cannot show counts as Cancel, as Chromium does when no dialog can run.
pub(crate) fn show_js_dialog(
    window: &Window,
    kind: JsDialogKind,
    message: &str,
    default_prompt: &str,
) -> (bool, String) {
    let look = js_dialog_look(kind);
    let mut buttons = vec![ButtonData {
        flags: MessageBoxButtonFlag::RETURNKEY_DEFAULT,
        button_id: ACCEPT,
        text: look.accept,
    }];
    if let Some(cancel) = look.cancel {
        buttons.push(ButtonData {
            flags: MessageBoxButtonFlag::ESCAPEKEY_DEFAULT,
            button_id: CANCEL,
            text: cancel,
        });
    }
    let flags = if look.warning {
        MessageBoxFlag::WARNING
    } else {
        MessageBoxFlag::INFORMATION
    };
    let title = if look.title.is_empty() {
        window.title()
    } else {
        look.title
    };
    let accepted = match show_message_box(flags, &buttons, title, message, window, None) {
        Ok(ClickedButton::CustomButton(button)) => button.button_id == ACCEPT,
        Ok(ClickedButton::CloseButton) => false,
        Err(_) => false,
    };
    js_dialog_answer(kind, accepted, default_prompt)
}

/// A finished file chooser: its id and the chosen paths (`None`: cancelled or failed).
pub(crate) type FileDialogResult = (DialogId, Option<Vec<PathBuf>>);

/// File choosers in flight. SDL3 answers on its own schedule (and maybe thread), so results
/// arrive through [`FileDialogs::finished`].
pub(crate) struct FileDialogs {
    sender: Sender<FileDialogResult>,
    receiver: Receiver<FileDialogResult>,
}

impl Default for FileDialogs {
    fn default() -> Self {
        let (sender, receiver) = channel();
        Self { sender, receiver }
    }
}

impl FileDialogs {
    /// Opens the chooser for `mode`, modal to `window`. If SDL refuses to open it, the result
    /// is a cancel, delivered like any other.
    pub(crate) fn open(&self, window: &Window, id: DialogId, mode: FileDialogMode) {
        let sender = self.sender.clone();
        let callback: DialogCallback = Box::new(move |result, _filter| {
            let paths = result.ok().filter(|paths: &Vec<PathBuf>| !paths.is_empty());
            let _ = sender.send((id, paths));
        });
        let opened = match mode {
            FileDialogMode::Open | FileDialogMode::OpenMultiple => show_open_file_dialog(
                &[],
                None::<PathBuf>,
                mode == FileDialogMode::OpenMultiple,
                window,
                callback,
            ),
            FileDialogMode::Save => show_save_file_dialog(&[], None::<PathBuf>, window, callback),
            FileDialogMode::OpenFolder => {
                show_open_folder_dialog(None::<PathBuf>, false, window, callback);
                Ok(())
            },
        };
        if opened.is_err() {
            let _ = self.sender.send((id, None));
        }
    }

    /// The choosers that finished since the last call.
    pub(crate) fn finished(&self) -> Vec<FileDialogResult> {
        self.receiver.try_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alert_has_only_ok_and_always_answers_ok() {
        let look = js_dialog_look(JsDialogKind::Alert);
        assert_eq!(look.cancel, None);
        assert_eq!(
            js_dialog_answer(JsDialogKind::Alert, false, ""),
            (true, String::new())
        );
    }

    #[test]
    fn confirm_and_prompt_can_be_cancelled() {
        assert_eq!(
            js_dialog_answer(JsDialogKind::Confirm, false, "x"),
            (false, String::new())
        );
        assert_eq!(
            js_dialog_answer(JsDialogKind::Prompt, false, "x"),
            (false, String::new())
        );
    }

    #[test]
    fn an_accepted_prompt_returns_its_default_text() {
        assert_eq!(
            js_dialog_answer(JsDialogKind::Prompt, true, "Ann"),
            (true, "Ann".to_owned())
        );
    }

    #[test]
    fn leaving_is_a_warning_with_leave_and_stay() {
        let look = js_dialog_look(JsDialogKind::BeforeUnload { is_reload: false });
        assert!(look.warning);
        assert_eq!((look.accept, look.cancel), ("Leave", Some("Stay")));
    }
}
