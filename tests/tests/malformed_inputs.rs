//! Exactly one thousand malformed inputs must be rejected cleanly.
//!
//! The test never catches panics: a panic is a failure. It exercises syntax,
//! typing, identifier and electrical invariant errors across the JSON parser
//! and network mapper.

use grid_fuzz::{generate_network, malformed_documents, Rng};
use grid_studio::network_json;

fn assert_rejected(document: &str, label: &str) {
    match network_json::parse_str(document) {
        Ok(_) => panic!("malformed input accepted ({label}): {document:?}"),
        Err(error) => {
            let message = error.to_string();
            assert!(!message.is_empty());
        }
    }
}

#[test]
fn one_thousand_malformed_inputs_fail_cleanly() {
    let mut rng = Rng::new(0xfeed_face_dead_beef);
    let mut valid_documents = Vec::new();
    while valid_documents.len() < 100 {
        if let Some(network) = generate_network(&mut rng) {
            valid_documents.push(network_json::to_string(&network));
        }
    }
    let mut checked = 0usize;
    let mut index = 0usize;
    while checked < 1_000 {
        let valid = &valid_documents[index % valid_documents.len()];
        let corpus = malformed_documents(valid);
        for document in corpus {
            if checked >= 1_000 {
                break;
            }
            assert_rejected(&document, "mutation corpus");
            checked += 1;
        }
        // Hand-written semantic failures cover fields the corpus may not hit.
        let semantic = match index % 10 {
            0 => r#"{"format":"grid-network/1","buses":[{"id":0,"kv":110,"kind":"slack"}],"lines":[{"id":0,"from":0,"to":9,"r_ohm":1,"x_ohm":2}]}"#.to_string(),
            1 => r#"{"format":"grid-network/1","buses":[{"id":0,"kv":110,"kind":"pv"}]}"#.to_string(),
            2 => r#"{"format":"grid-network/1","buses":[{"id":0,"kv":110,"kind":"slack"},{"id":0,"kv":110,"kind":"pq"}]}"#.to_string(),
            3 => r#"{"format":"grid-network/1","buses":[{"id":0,"kv":-1,"kind":"slack"}]}"#.to_string(),
            4 => r#"{"format":"grid-network/1","buses":[{"id":0,"kv":110,"kind":"slack"}],"generators":[{"id":0,"bus":0,"p_mw":10,"pmax_mw":5}]}"#.to_string(),
            5 => r#"{"format":"grid-network/1","buses":[{"id":0,"kv":110,"kind":"slack"}],"loads":[{"id":0,"bus":0,"p_mw":-1}]}"#.to_string(),
            6 => r#"{"format":"grid-network/1","buses":[{"id":0,"kv":110,"kind":"slack"}],"lines":[{"id":0,"from":0,"to":0,"r_ohm":1,"x_ohm":1}]}"#.to_string(),
            7 => {
                let mut text = String::from("{\"format\":\"grid-network/1\",\"buses\":[");
                text.push_str(&"[".repeat(70));
                text
            }
            8 => "{".to_string(),
            _ => {
                // Random JSON-shaped garbage.
                let alphabet = b"{}[],:\"\\ntf0123456789.eE+- xyz#";
                let mut text = String::new();
                for _ in 0..rng.index(1, 80) {
                    text.push(alphabet[rng.index(0, alphabet.len())] as char);
                }
                text
            }
        };
        if checked < 1_000 {
            assert_rejected(&semantic, "semantic case");
            checked += 1;
        }
        index += 1;
    }
    assert_eq!(checked, 1_000);
}
