use super::*;
use objc2_app_kit::NSSpellChecker;
use objc2_foundation::{NSRange, NSString};

use objc2::rc::Retained;

pub(super) enum Language {
    System,
    Tag(Retained<NSString>),
}

pub(super) fn dictionary(dictionary: Dictionary) -> Option<Language> {
    let checker = NSSpellChecker::sharedSpellChecker();
    let languages = checker.availableLanguages();
    match dictionary {
        Dictionary::System => (languages.count() != 0).then_some(Language::System),
        Dictionary::Vietnamese => (0..languages.count())
            .map(|i| languages.objectAtIndex(i))
            .find(|tag| tag.to_string().split(['-', '_']).next() == Some("vi"))
            .map(Language::Tag),
    }
}

pub(super) fn check(dictionary: &Language, words: &[String], found: &mut Corrections) {
    let checker = NSSpellChecker::sharedSpellChecker();
    let language = match dictionary {
        Language::System => None,
        Language::Tag(tag) => Some(&**tag),
    };
    for word in words {
        let value = NSString::from_str(word);
        // The optional word-count pointer may be null. Passing the language
        // here avoids changing AppKit's shared language for other windows.
        let range = unsafe {
            checker.checkSpellingOfString_startingAt_language_wrap_inSpellDocumentWithTag_wordCount(
                &value,
                0,
                language,
                false,
                0,
                std::ptr::null_mut(),
            )
        };
        if range.length == 0 {
            continue;
        }
        let guesses = checker.guessesForWordRange_inString_language_inSpellDocumentWithTag(
            NSRange::new(0, word.encode_utf16().count()),
            &value,
            language,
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
}
