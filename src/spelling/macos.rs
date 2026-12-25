use super::*;
use objc2_app_kit::NSSpellChecker;
use objc2_foundation::{NSRange, NSString};

pub(super) fn check(words: &[String], found: &mut Corrections) -> Result<()> {
    let checker = NSSpellChecker::sharedSpellChecker();
    anyhow::ensure!(
        checker.availableLanguages().count() > 0,
        "No macOS spelling dictionary. Enable a language in Keyboard settings."
    );
    for word in words {
        let value = NSString::from_str(word);
        let range = checker.checkSpellingOfString_startingAt(&value, 0);
        if range.length == 0 {
            continue;
        }
        let guesses = checker.guessesForWordRange_inString_language_inSpellDocumentWithTag(
            NSRange::new(0, word.encode_utf16().count()),
            &value,
            None,
            0,
        );
        let values = guesses
            .map(|list| {
                (0..list.count().min(5))
                    .map(|i| list.objectAtIndex(i).to_string())
                    .collect()
            })
            .unwrap_or_default();
        found.insert(word.clone(), values);
    }
    Ok(())
}
