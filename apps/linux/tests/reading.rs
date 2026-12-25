// Spans past the text, or cut inside a character, are not read.
use dengjen_app::{sentences, Sentence};
use dengjen_gtk::text::readable;

fn span(bytes: std::ops::Range<usize>) -> Sentence {
    Sentence {
        utf16: bytes.clone(),
        bytes,
    }
}

#[test]
fn readable_keeps_every_sentence_of_the_text_in_order() {
    let text = "Çawa yî? Baş im.";
    let (kept, texts) = readable(text, sentences(text));
    assert_eq!(kept, sentences(text));
    assert_eq!(texts, ["Çawa yî?", "Baş im."]);
}

#[test]
fn readable_leaves_out_a_span_past_the_end() {
    let text = "Erê. Na.";
    assert_eq!(text.len(), 9);
    let (kept, texts) = readable(text, vec![span(0..5), span(6..40), span(6..9)]);
    assert_eq!(kept, [span(0..5), span(6..9)]);
    assert_eq!(texts, ["Erê.", "Na."]);
}

#[test]
fn readable_leaves_out_a_span_inside_a_character() {
    let text = "Çawa";
    assert_eq!(text.len(), 5);
    let (kept, texts) = readable(text, vec![span(1..4), span(0..5)]);
    assert_eq!(kept, [span(0..5)]);
    assert_eq!(texts, ["Çawa"]);
}

#[test]
fn readable_with_no_span_in_the_text_is_empty() {
    let (kept, texts) = readable("Erê.", vec![span(10..12)]);
    assert!(kept.is_empty());
    assert!(texts.is_empty());
}
