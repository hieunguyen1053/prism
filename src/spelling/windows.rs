use super::*;
use windows::{
    Win32::{
        Globalization::{GetUserDefaultLocaleName, ISpellCheckerFactory, SpellCheckerFactory},
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, CoUninitialize,
        },
    },
    core::{HSTRING, PWSTR},
};

// All COM objects are created, used and released on this worker.
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}
pub(super) fn check(
    dictionary: Dictionary,
    words: &[String],
    found: &mut Corrections,
) -> Result<()> {
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return Ok(());
        }
        let _apartment = Apartment;
        let Ok(factory): windows::core::Result<ISpellCheckerFactory> =
            CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER)
        else {
            return Ok(());
        };
        let language = match dictionary {
            Dictionary::System => {
                let mut locale = [0u16; 85];
                let len = GetUserDefaultLocaleName(&mut locale);
                if len <= 1 {
                    return Ok(());
                }
                HSTRING::from_wide(&locale[..len as usize - 1])
            }
            Dictionary::Vietnamese => HSTRING::from("vi-VN"),
        };
        if !factory
            .IsSupported(&language)
            .is_ok_and(|supported| supported.as_bool())
        {
            return Ok(());
        }
        let Ok(checker) = factory.CreateSpellChecker(&language) else {
            return Ok(());
        };
        for word in words {
            let value = HSTRING::from(word.as_str());
            let errors = checker.Check(&value)?;
            let mut error = None;
            errors.Next(&mut error).ok()?;
            if error.is_none() {
                continue;
            }
            let mut guesses = Vec::new();
            if let Ok(suggestions) = checker.Suggest(&value) {
                for _ in 0..5 {
                    let mut next = [PWSTR::null()];
                    let mut count = 0;
                    let status = suggestions.Next(&mut next, Some(&mut count));
                    if status.is_err() || count == 0 || next[0].is_null() {
                        break;
                    }
                    let s = next[0].to_string();
                    CoTaskMemFree(Some(next[0].0.cast()));
                    if let Ok(s) = s {
                        guesses.push(s)
                    }
                }
            }
            found.insert(word.clone(), guesses);
        }
    }
    Ok(())
}
