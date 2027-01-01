//! The game starts in the player's language: the languages of the operating system become
//! Chromium's (`navigator.language`, `navigator.languages`, `Intl`, the `Accept-Language` header
//! and the texts of page controls such as form validation). CEF alone reports `en-US` everywhere.
//!
//! SDL3 reads them on every system (`SDL_GetPreferredLocales`); the safe `sdl3` crate does not
//! wrap the call. Its environment variable `SDL_PREFERRED_LOCALES=it_IT,en_US` replaces them, to
//! try a translation.
//!
//! Platform-neutral: the macOS and Linux players compile this file unchanged through `#[path]`.

use std::ffi::{CStr, c_char};

use sdl3::sys::{locale::SDL_GetPreferredLocales, stdinc::SDL_free};
use welding::CefRuntimeConfig;

/// Sets the system's languages in `config` and returns them for the log. When the system gives
/// none (Linux with `LANG=C`) CEF's default stays.
pub(crate) fn follow_system(config: &mut CefRuntimeConfig) -> Option<String> {
    let languages = crate::game_rules::accept_languages(&system_locales())?;
    let first = languages.split(',').next()?.to_owned();
    config
        .command_line_switches
        .push(("lang".to_owned(), Some(first)));
    config.accept_language_list = Some(languages.clone());
    Some(languages)
}

/// Language and country of each system locale, the preferred one first.
fn system_locales() -> Vec<(String, Option<String>)> {
    let text = |pointer: *const c_char| {
        // SAFETY: SDL gives null or a NUL-terminated string that lives as long as the list.
        (!pointer.is_null()).then(|| unsafe { CStr::from_ptr(pointer) }.to_string_lossy().into())
    };
    let mut found = Vec::new();
    // SAFETY: needs no SDL_Init. The result is null or a list of `count` valid pointers in one
    // allocation, freed once after its strings are copied.
    unsafe {
        let mut count = 0;
        let list = SDL_GetPreferredLocales(&mut count);
        if list.is_null() {
            return found;
        }
        for index in 0..usize::try_from(count).unwrap_or(0) {
            let locale = *list.add(index);
            if locale.is_null() {
                break;
            }
            if let Some(language) = text((*locale).language) {
                found.push((language, text((*locale).country)));
            }
        }
        SDL_free(list.cast());
    }
    found
}
