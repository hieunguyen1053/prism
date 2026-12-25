//! Enchant 2 is optional. Resolve the C API at runtime so an installation
//! without dictionaries (or the library itself) still launches normally.
use super::*;
use anyhow::Context as _;
use libloading::Library;
use std::ffi::{CStr, CString, c_char, c_int, c_void};

type Handle = *mut c_void;
pub(super) fn check(words: &[String], found: &mut Corrections) -> Result<()> {
    let language = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|key| std::env::var(key).ok().filter(|s| !s.is_empty()))
        .unwrap_or_default();
    let locale = language.split(['.', '@']).next().unwrap_or("");
    anyhow::ensure!(
        !matches!(locale, "" | "C" | "POSIX"),
        "Choose a desktop language with an installed spelling dictionary."
    );
    let tag = CString::new(locale)?;
    // All pointers stay on this thread. Load every required function before
    // allocating resources, and free each list, dictionary and broker in order.
    unsafe {
        let lib = Library::new("libenchant-2.so.2")
            .context("Install Enchant 2 and a spelling dictionary to check prose.")?;
        let init = lib.get::<unsafe extern "C" fn() -> Handle>(b"enchant_broker_init")?;
        let free = lib.get::<unsafe extern "C" fn(Handle)>(b"enchant_broker_free")?;
        let request = lib.get::<unsafe extern "C" fn(Handle, *const c_char) -> Handle>(
            b"enchant_broker_request_dict",
        )?;
        let release =
            lib.get::<unsafe extern "C" fn(Handle, Handle)>(b"enchant_broker_free_dict")?;
        let check = lib.get::<unsafe extern "C" fn(Handle, *const c_char, isize) -> c_int>(
            b"enchant_dict_check",
        )?;
        let suggest = lib.get::<unsafe extern "C" fn(
            Handle,
            *const c_char,
            isize,
            *mut usize,
        ) -> *mut *mut c_char>(b"enchant_dict_suggest")?;
        let free_list = lib.get::<unsafe extern "C" fn(Handle, *mut *mut c_char)>(
            b"enchant_dict_free_string_list",
        )?;
        let broker = init();
        anyhow::ensure!(!broker.is_null(), "Cannot start Enchant 2.");
        let dict = request(broker, tag.as_ptr());
        if dict.is_null() {
            free(broker);
            anyhow::bail!(
                "No Enchant dictionary for {locale}. Install a matching Hunspell dictionary."
            );
        }
        for word in words {
            let ptr = word.as_ptr().cast();
            let len = word.len() as isize;
            if check(dict, ptr, len) != 1 {
                continue;
            }
            let mut count = 0;
            let list = suggest(dict, ptr, len, &mut count);
            let mut guesses = Vec::new();
            if !list.is_null() {
                for index in 0..count.min(5) {
                    let p = *list.add(index);
                    if p.is_null() {
                        break;
                    }
                    guesses.push(CStr::from_ptr(p).to_string_lossy().into_owned());
                }
                free_list(dict, list);
            }
            found.insert(word.clone(), guesses);
        }
        release(broker, dict);
        free(broker);
    }
    Ok(())
}
