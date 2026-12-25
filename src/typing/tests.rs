use super::*;

fn found(text: &str, keys: usize) -> Found {
    Found { text: text.encode_utf16().collect(), keys, cuts: vec![keys], source: 1, flags: 0, code: vec![] }
}

/// Pick a text that takes these keys, and confirm it.
fn pick(typing: &mut Typing, text: &str, keys: usize) -> usize {
    let revision = typing.revision();
    typing.show(revision, 7, 0, vec![found(text, keys)]).unwrap();
    let edit = typing.pick(revision, 7, 0).unwrap();
    typing.confirm(edit.action, true).unwrap();
    edit.keys
}

fn ended(typing: &Typing) -> Vec<Vec<(String, String)>> {
    let part = |part: &Part| (String::from_utf16(&part.text).unwrap(), part.keys.clone());
    typing.ended().map(|phrase| phrase.0.iter().map(part).collect()).collect()
}

fn learned(typing: &Typing) -> Vec<Option<String>> {
    typing.ended().map(|phrase| phrase.learned().map(|text| String::from_utf16(&text).unwrap())).collect()
}

#[test]
fn a_pick_takes_its_keys_and_the_last_pick_ends_the_phrase() {
    let mut typing = Typing::new(true, 0);
    for key in ["s", "u", "c", "l"] {
        typing.key(key).unwrap();
    }
    assert_eq!((pick(&mut typing, "你", 2), typing.keys()), (2, "cl"));
    assert_eq!(typing.ended().count(), 0);
    pick(&mut typing, "好", 2);
    assert_eq!(ended(&typing), [[("你".into(), "su".into()), ("好".into(), "cl".into())]]);
    assert_eq!(learned(&typing), [Some("你好".into())]);
    // The next word is a new phrase. One pick for all keys is no new phrase.
    typing.key("wu0").unwrap();
    pick(&mut typing, "天", 3);
    assert_eq!(learned(&typing), [Some("你好".into()), None]);
}

/// The input ends before the last pick.
#[test]
fn an_early_end_keeps_two_picks_and_drops_one() {
    for with_backspace in [false, true] {
        for (texts, expected) in [(&["天"][..], vec![]), (&["天", "氣"], vec![Some("天氣".to_string())])] {
            let mut typing = Typing::new(true, 0);
            typing.key("wu0fu4c").unwrap();
            for text in texts {
                pick(&mut typing, text, 3);
            }
            if with_backspace {
                while !typing.keys().is_empty() {
                    typing.backspace().unwrap();
                }
            } else {
                typing.end();
            }
            assert_eq!((typing.keys(), learned(&typing)), ("", expected));
            // The next word does not join the old phrase.
            typing.key("su3").unwrap();
            pick(&mut typing, "你", 3);
            assert_eq!(ended(&typing).last().unwrap().len(), 1);
        }
    }
}

#[test]
fn an_old_list_gives_no_pick() {
    let mut typing = Typing::new(true, 0);
    let first = typing.key("su").unwrap();
    typing.show(first, 7, 0, vec![found("你", 2)]).unwrap();
    // Another table, a place without a result, and a list of an earlier key
    assert_eq!(typing.pick(first, 8, 0), Err(Refusal::Outdated));
    assert_eq!(typing.pick(first, 7, 1), Err(Refusal::Unknown));
    let second = typing.key("3").unwrap();
    assert_eq!(typing.pick(first, 7, 0), Err(Refusal::Outdated));
    assert_eq!(typing.pick(second, 7, 0), Err(Refusal::Outdated));
    // The user typed during this search.
    assert_eq!(typing.show(first, 7, 0, vec![]), Err(Refusal::Outdated));
    // The same keys again are also another revision.
    assert_ne!(typing.backspace().unwrap(), first);
    assert_eq!(typing.keys(), "su");
}

#[test]
fn a_pick_changes_nothing_before_the_confirmation() {
    let mut typing = Typing::new(true, 0);
    let revision = typing.key("sucl").unwrap();
    typing.show(revision, 7, 0, vec![found("你", 2)]).unwrap();
    let edit = typing.pick(revision, 7, 0).unwrap();
    assert_eq!((edit.keys, edit.rest, typing.keys()), (2, 2, "sucl"));
    // Another call must wait.
    assert_eq!(typing.pick(revision, 7, 0), Err(Refusal::Waiting));
    assert_eq!(typing.key("3"), Err(Refusal::Waiting));
    assert_eq!(typing.backspace(), Err(Refusal::Waiting));
    assert_eq!(typing.confirm(edit.action + 1, true), Err(Refusal::Unknown));
    // The host could not commit the text. The list is still correct.
    assert_eq!(typing.confirm(edit.action, false), Ok(revision));
    assert_eq!(typing.confirm(edit.action, false), Err(Refusal::Unknown));
    let edit = typing.pick(revision, 7, 0).unwrap();
    assert!(typing.confirm(edit.action, true).unwrap() > revision);
    assert_eq!(typing.keys(), "cl");
    // The end of the input also drops a pick that waits.
    let revision = typing.revision();
    typing.show(revision, 7, 0, vec![found("好", 2)]).unwrap();
    let edit = typing.pick(revision, 7, 0).unwrap();
    typing.end();
    assert_eq!(typing.confirm(edit.action, true), Err(Refusal::Unknown));
    assert_eq!(typing.ended().count(), 0);
}

#[test]
fn a_space_after_a_pick_goes_with_it() {
    for (phonetic, rest) in [(true, "cl"), (false, " cl")] {
        let mut typing = Typing::new(phonetic, 0);
        typing.key("su cl").unwrap();
        assert_eq!(pick(&mut typing, "你", 2), 5 - rest.len());
        assert_eq!(typing.keys(), rest);
    }
    // The Space can be the last key.
    let mut typing = Typing::new(true, 0);
    typing.key("su3 ").unwrap();
    pick(&mut typing, "你", 3);
    assert_eq!((typing.keys(), typing.ended().count()), ("", 1));
}

#[test]
fn learning_has_a_limit_for_the_characters() {
    for (texts, expected) in [(&["天氣", "很好"][..], true), (&["天氣", "很", "好嗎"], false), (&["𠮷", "野", "家", "好"], true)] {
        let mut typing = Typing::new(false, 0);
        typing.key(&"a".repeat(texts.len())).unwrap();
        for text in texts {
            pick(&mut typing, text, 1);
        }
        assert_eq!(learned(&typing)[0].is_some(), expected, "{texts:?}");
        assert_eq!(ended(&typing)[0].len(), texts.len());
    }
}

#[test]
fn the_ended_phrases_have_a_limit() {
    let mut typing = Typing::new(false, 0);
    for i in 0..WAITING + 3 {
        typing.key(&"a".repeat(i + 1)).unwrap();
        pick(&mut typing, "天", i + 1);
    }
    assert_eq!(typing.ended().count(), WAITING);
    assert_eq!(typing.ended().next().unwrap().0[0].keys.len(), 4);
}

/// The first result only confirms the order. Another result, more than one pick, or an unknown phrase is a decision.
#[test]
fn the_first_result_teaches_only_an_unknown_phrase() {
    let list = |source: u32| {
        let mut list = vec![found("天氣", 6), found("天器", 6)];
        list.iter_mut().for_each(|one| one.source = source);
        list
    };
    for (index, source, teaches) in [(0, TABLE, false), (0, MODEL, false), (0, LEARNED, false), (1, MODEL, true), (0, 8, true), (1, 8, true)] {
        let mut typing = Typing::new(true, 0);
        typing.key("wu0fu4").unwrap();
        let revision = typing.revision();
        typing.show(revision, 7, 0, list(source)).unwrap();
        let edit = typing.pick(revision, 7, index).unwrap();
        typing.confirm(edit.action, true).unwrap();
        let ended = typing.take_ended().0;
        assert_eq!(ended.iter().map(Ended::teaches).collect::<Vec<_>>(), [teaches], "{index} {source}");
    }
    // The user made a known phrase from its characters, because the list did not start with it.
    let mut typing = Typing::new(true, 0);
    typing.key("wu0fu4").unwrap();
    typing.show(typing.revision(), 7, 0, list(MODEL)).unwrap();
    pick(&mut typing, "天", 3);
    pick(&mut typing, "氣", 3);
    let ended = typing.take_ended().0;
    assert!(ended[0].known && ended[0].teaches());
}

/// The first result for the same keys lost against the text of the user.
#[test]
fn the_rejected_phrase_has_the_same_keys() {
    let list = || vec![found("田", 3), found("天器", 6), found("天氣", 6)];
    let rejected = |work: &dyn Fn(&mut Typing)| {
        let mut typing = Typing::new(true, 0);
        typing.key("wu0fu4").unwrap();
        typing.show(typing.revision(), 7, 0, list()).unwrap();
        work(&mut typing);
        typing.take_ended().0.iter().map(|one| one.rejected.as_ref().map(|text| String::from_utf16_lossy(text))).collect::<Vec<_>>()
    };
    let choose = |typing: &mut Typing, index: usize| {
        let edit = typing.pick(typing.revision(), 7, index).unwrap();
        typing.confirm(edit.action, true).unwrap();
    };
    assert_eq!(rejected(&|typing| choose(typing, 1)), [None]);
    assert_eq!(rejected(&|typing| choose(typing, 2)), [Some("天器".to_string())]);
    // The user makes the phrase from its characters.
    assert_eq!(rejected(&|typing| {
        choose(typing, 0);
        pick(typing, "氣", 3);
    }), [Some("天器".to_string())]);
    // More keys came after the first pick, so the phrase has other keys.
    assert_eq!(rejected(&|typing| {
        choose(typing, 0);
        typing.key("cp3").unwrap();
        pick(typing, "氣", 3);
        pick(typing, "很", 3);
    }), [None]);
}

/// ONE_LEARNING_RULE.md, section 5: with a text before the input, only the first result without this text can lose uses.
#[test]
fn a_text_before_the_input_lowers_no_count_of_its_own_result() {
    // The user sees 天器 first. The first result without the text can come before the pick, after it, or never.
    let rejected = |index: usize, without: &str, when: usize| {
        let mut typing = Typing::new(true, 0);
        typing.key("wu0fu4").unwrap();
        typing.set_before(&[0x4eca]);
        let revision = typing.revision();
        let wide = |text: &str| text.encode_utf16().collect::<Word>();
        let tell = |typing: &mut Typing, now: usize| {
            if now == when {
                typing.without_text(revision, wide(without));
            }
        };
        typing.show(revision, 7, 0, vec![found("天器", 6), found("天氣", 6), found("田器", 6)]).unwrap();
        tell(&mut typing, 0);
        let edit = typing.pick(revision, 7, index).unwrap();
        tell(&mut typing, 1);
        typing.confirm(edit.action, true).unwrap();
        // This is too late, because the input ended.
        tell(&mut typing, 2);
        typing.take_ended().0[0].rejected.as_ref().map(|text| String::from_utf16_lossy(text))
    };
    for when in 0..=3 {
        let known = |text: &str| (when < 2).then(|| text.to_string());
        // The pick of the first result that the user sees is no new decision.
        assert_eq!(rejected(0, "天氣", when), None, "{when}");
        // The pick is the first result without the text.
        assert_eq!(rejected(1, "天氣", when), None, "{when}");
        // The pick is neither of them. The result that the text brought to the first place loses nothing.
        assert_eq!(rejected(2, "天氣", when), known("天氣"), "{when}");
        assert_eq!(rejected(2, "天器", when), known("天器"), "{when}");
    }
}
