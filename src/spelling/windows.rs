use super::*;
use anyhow::Context as _;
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
pub(super) fn check(words: &[String], found: &mut Corrections) -> Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .context("Windows spelling service is unavailable")?;
        let _apartment = Apartment;
        let factory: ISpellCheckerFactory =
            CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER)
                .context("Windows spelling service is unavailable")?;
        let mut locale = [0u16; 85];
        let len = GetUserDefaultLocaleName(&mut locale);
        anyhow::ensure!(len > 1, "No Windows proofing language selected");
        let language = HSTRING::from_wide(&locale[..len as usize - 1]);
        let checker = factory
            .CreateSpellChecker(&language)
            .with_context(|| format!("Install Windows spelling support for {language}."))?;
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
