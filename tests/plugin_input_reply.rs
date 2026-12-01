//! **The guide's own examples are the tested form, and the reply says only what has happened.**
//!
//! `bevy_fairy#16` was filed because an agent followed `docs/guide/input.md` for a chord, got
//! `success: true` ten times, and the host never moved. Two distinct faults can produce that, and
//! this file pins both against the documented JSON rather than against a paraphrase of it:
//!
//! 1. **The documented chord is three calls.** A modifier is its own `Press`/`Release` pair around
//!    the key it modifies; there is no `modifiers` field, and one sent is refused by name
//!    (`tests/plugin_input_params.rs`). The three calls are run here in the order the guide prints
//!    them, and the frames after them are read off Bevy's own `ButtonInput`.
//! 2. **The reply claims a queue, never a delivery.** Input is applied in `PreUpdate` on the frame
//!    after the call, so at reply time nothing has reached the game yet. A reply that said
//!    "injected" made a broken injection indistinguishable from a handler that ignored the key,
//!    which is what sent the reporter to the host.
//!
//! Every JSON call is read out of `docs/guide/input.md` at test time, so a guide that drifts from
//! the method fails here instead of in an agent's transcript.

use bevy::ecs::system::RunSystemOnce;
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy_fairy::{apply_pending_input, handle_input, DebugCursor, PendingInput};
use serde_json::Value;

/// A `bevy_fairy/input` app wired the way `DebuggerPlugin` wires it: the queue, the injected cursor,
/// and `apply_pending_input` **before** `InputSystems` so Bevy folds the messages it writes.
fn app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .add_plugins(bevy::input::InputPlugin)
        .init_resource::<PendingInput>()
        .init_resource::<DebugCursor>()
        .add_systems(PreUpdate, apply_pending_input.before(InputSystems));
    app
}

/// One call through the method's own body, as the BRP handler reaches it.
fn call(app: &mut App, params: &Value) -> Result<Value, String> {
    match app.world_mut().run_system_once_with(handle_input, Some(params.clone())) {
        Ok(Ok(reply)) => Ok(reply),
        Ok(Err(error)) => Err(error.message),
        Err(error) => panic!("the handler panicked on {params}: {error}"),
    }
}

/// The JSON calls printed in the first `jsonc` block under the `## <heading>` of the guide.
///
/// Read from the document rather than copied: the point of the test is that the *published* form
/// works, and a copy would keep passing after the guide was rewritten.
fn documented_calls(heading: Option<&str>) -> Vec<Value> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/guide/input.md");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("reading {} failed: {e}", path.display()));

    let mut lines = text.lines();
    let mut body = Vec::new();
    // `None` means the first block in the file, which is the one before any `##` heading.
    if let Some(heading) = heading {
        let marker = format!("## {heading}");
        let found = lines.by_ref().any(|line| line.trim() == marker);
        assert!(found, "docs/guide/input.md has no `{marker}` section");
    }
    let mut in_block = false;
    for line in lines {
        if !in_block {
            if line.trim() == "```jsonc" {
                in_block = true;
            }
            continue;
        }
        if line.trim() == "```" {
            break;
        }
        body.push(line);
    }
    assert!(in_block, "docs/guide/input.md has no jsonc block for {heading:?}");

    // A trailing `// ...` comment is prose about the call. There is no `//` inside any of these
    // calls, and a call that acquired one would fail to parse below rather than be silently skipped.
    body.iter()
        .filter_map(|line| {
            let call = line.split("//").next().unwrap_or_default().trim();
            if call.is_empty() {
                return None;
            }
            Some(serde_json::from_str(call).unwrap_or_else(|e| {
                panic!("docs/guide/input.md prints a call that is not JSON: {call} ({e})")
            }))
        })
        .collect()
}

/// Every form the guide prints as a call is a form the method accepts, and the reply says how many
/// commands it queued — one per call, except `text`, which is one per character. A documented call
/// that is refused, or answered with nothing queued, would make the guide wrong to every agent that
/// follows it.
#[test]
fn every_call_the_guide_prints_is_accepted_and_says_what_it_queued() {
    let calls = documented_calls(None);
    assert!(calls.len() >= 5, "the guide prints its examples: {:?}", calls);
    let mut app = app();
    for params in calls {
        let reply = call(&mut app, &params).unwrap_or_else(|message| {
            panic!("the guide prints {params}, which was refused: {message}")
        });
        let expected = match params.get("text").and_then(Value::as_str) {
            Some(text) => text.chars().count(),
            None => 1,
        };
        assert_eq!(
            reply["queued"].as_u64(),
            Some(expected as u64),
            "the reply counts what the call queued: {params} answered {reply}"
        );
    }
}

/// **The chord the guide prints, run as printed.** Three calls, in the order the document lists
/// them; the modifier is held on the frame the key taps and released on the frame after.
#[test]
fn the_guides_chord_holds_the_modifier_when_the_key_taps() {
    let calls = documented_calls(Some("Chords"));
    assert_eq!(
        calls.len(),
        3,
        "the guide's chord is a Press, the key, and a Release: {calls:?}"
    );

    let mut app = app();
    for params in &calls {
        call(&mut app, params)
            .unwrap_or_else(|message| panic!("the guide's chord call {params} was refused: {message}"));
    }

    // The frame the queue drains into: `Press control`, `Tap digit`, and the release deferred behind
    // the digit (one command per key per frame).
    app.update();
    let keys = app.world().resource::<ButtonInput<KeyCode>>();
    assert!(
        keys.pressed(KeyCode::ControlLeft),
        "the modifier is held on the frame the key taps (bevy_fairy#16): {calls:?}"
    );
    assert!(
        keys.just_pressed(KeyCode::Digit7),
        "the tapped key is just-pressed on that frame, which is what a `just_pressed` reader tests: \
         {calls:?}"
    );

    app.update();
    let keys = app.world().resource::<ButtonInput<KeyCode>>();
    assert!(
        keys.just_released(KeyCode::Digit7),
        "and the tap releases on the frame after: {calls:?}"
    );
    assert!(
        keys.just_released(KeyCode::ControlLeft),
        "the modifier's own Release lands on that frame too: {calls:?}"
    );
    assert!(
        !keys.pressed(KeyCode::ControlLeft) && !keys.pressed(KeyCode::Digit7),
        "nothing is left held once the three documented calls have been applied: {calls:?}"
    );
}

/// **The reply is a claim about the queue, and it is true.** It says the input is queued for the
/// next `PreUpdate` and never that it was delivered — at reply time the frame has not run — and the
/// key does arrive on that frame.
#[test]
fn the_reply_says_queued_and_the_next_frame_delivers_the_key() {
    let mut app = app();
    let params = serde_json::json!({"kind": "Keyboard", "key": "KeyQ", "action": "Tap"});
    let reply = call(&mut app, &params).expect("a documented form");

    let message = reply["message"].as_str().unwrap_or_default().to_lowercase();
    assert!(
        message.contains("queued") && message.contains("preupdate"),
        "the reply says the input is queued for the next PreUpdate: {reply}"
    );
    for claim in ["injected", "delivered", "was sent", "has reached"] {
        assert!(
            !message.contains(claim),
            "the reply must not claim `{claim}`: at reply time no frame has run, and an agent that \
             reads a delivery claim cannot tell a broken injection from a handler that ignored the \
             key (bevy_fairy#16). Reply: {reply}"
        );
    }

    // The queue's claim, checked against the game's own input state rather than against the reply.
    let before = app.world().resource::<ButtonInput<KeyCode>>();
    assert!(!before.pressed(KeyCode::KeyQ), "nothing has been applied yet: {reply}");
    app.update();
    let after = app.world().resource::<ButtonInput<KeyCode>>();
    assert!(
        after.just_pressed(KeyCode::KeyQ),
        "the key the reply said was queued is just-pressed on the next frame: {reply}"
    );
}

/// **A call that delivers nothing is an error, not `success: true`.** A key Bevy does not know is
/// refused at the door, and the frames after it show no key pressed at all — which is the reading
/// an agent needs to tell "the method rejected my call" from "the host ignored it".
#[test]
fn a_call_that_cannot_deliver_is_refused_and_leaves_input_untouched() {
    let mut app = app();
    let params = serde_json::json!({"kind": "Keyboard", "key": "NoSuchKey", "action": "Tap"});
    let message = call(&mut app, &params).expect_err("an unknown key name is refused");
    assert!(message.contains("NoSuchKey"), "the refusal names the key: {message}");

    for _ in 0..2 {
        app.update();
    }
    let keys = app.world().resource::<ButtonInput<KeyCode>>();
    assert!(
        keys.get_pressed().next().is_none() && keys.get_just_pressed().next().is_none(),
        "a refused call queues nothing and presses nothing"
    );
}
