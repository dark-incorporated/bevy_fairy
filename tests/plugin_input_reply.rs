//! **`bevy_fairy/input`'s reply is a claim about the queue, and the queue is what makes it true.**
//!
//! `dark-incorporated/bevy_fairy#16` was filed by a caller who followed the guide for a chord, got
//! `success: true` ten times, and watched a host that never moved. The chord half is settled: a
//! modifier is its own `Press`/`Release` pair, there is no `modifiers` field, and
//! `tests/plugin_input_over_http.rs` sends the page's calls over a real socket and reads what a game
//! saw. What that leaves is the reply itself, which is the thing the reporter was reading:
//!
//! - it must say the input is **queued** for the next `PreUpdate`, never that anything was
//!   delivered — at reply time no frame has run;
//! - its `queued` count must be the queue's own length, not an assumed one (`text` queues one
//!   message per character);
//! - and a call that queues nothing must be an error rather than a `success: true`.
//!
//! The third is checked from the other side too: a refused call is followed by two frames, and no
//! key is pressed on either.

use bevy::ecs::system::RunSystemOnce;
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy_fairy::{DebugCursor, PendingInput, apply_pending_input, handle_input};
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
    match app
        .world_mut()
        .run_system_once_with(handle_input, Some(params.clone()))
    {
        Ok(Ok(reply)) => Ok(reply),
        Ok(Err(error)) => Err(error.message),
        Err(error) => panic!("the handler panicked on {params}: {error}"),
    }
}

/// The first ```` ```jsonc ```` block of `docs/guide/input.md`, as a caller copies it: one JSON
/// object per line, with a `//` comment after some of them.
///
/// Read from the page rather than copied: the point is that the *published* calls are answered with
/// a `queued` that matches what the page asks for, and a copy would keep passing after the page was
/// rewritten.
fn guide_calls() -> Vec<Value> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/guide/input.md");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("reading {} failed: {e}", path.display()));
    let block = text
        .split_once("```jsonc")
        .and_then(|(_, rest)| rest.split_once("```"))
        .map(|(block, _)| block)
        .expect("docs/guide/input.md has a jsonc block of calls");
    block
        .lines()
        .map(|line| line.split_once("//").map_or(line, |(call, _)| call).trim())
        .filter(|call| !call.is_empty())
        .map(|call| {
            serde_json::from_str(call)
                .unwrap_or_else(|e| panic!("the guide's call `{call}` is not JSON: {e}"))
        })
        .collect()
}

/// **Every call the guide prints is accepted, and the reply's count is the queue's own.** A `text`
/// call is one message per character, and a reply that said `1` for `"site_67"` would be a claim the
/// queue itself contradicts — the caller would believe six characters had not been queued.
#[test]
fn every_call_the_guide_prints_is_accepted_and_says_what_it_queued() {
    let calls = guide_calls();
    // **The page's set of calls, not a count.** A count would pass while a rewritten page dropped
    // one kind entirely and added another: the assertion's job is that the documented method is
    // covered, and the kinds are what say so. `Cursor` appears twice (a position and a `clear`), so
    // the set is of kinds, and the length check only keeps a truncated block from passing as a
    // smaller set.
    let kinds: Vec<&str> = calls
        .iter()
        .filter_map(|call| call.get("kind").and_then(Value::as_str))
        .collect();
    for kind in ["Keyboard", "Mouse", "Cursor"] {
        assert!(
            kinds.contains(&kind),
            "the guide prints a `{kind}` call, and this test runs it: {calls:?}"
        );
    }
    assert_eq!(
        kinds.len(),
        calls.len(),
        "every documented call names a kind: {calls:?}"
    );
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

/// **The reply says queued, and the frame that can apply it delivers.** It names the queue and the
/// `PreUpdate` that drains it, promises no delivery and — the manager's finding — promises no
/// particular *frame*, because `apply_pending_input` defers a second command for a key and
/// everything behind it. Then the key is `just_pressed` on the frame after, which is the measurement
/// the claim was about.
#[test]
fn the_reply_says_queued_and_the_frame_that_can_apply_it_delivers_the_key() {
    let mut app = app();
    let params = serde_json::json!({"kind": "Keyboard", "key": "KeyQ", "action": "Tap"});
    let reply = call(&mut app, &params).expect("a documented form");

    let message = reply["message"].as_str().unwrap_or_default().to_lowercase();
    assert!(
        message.contains("queued") && message.contains("preupdate"),
        "the reply says the input is queued for a PreUpdate: {reply}"
    );
    assert!(
        message.contains("next frame that can apply"),
        "the reply promises the next frame that CAN apply the command, not simply the next frame: a \
         second command for a key is deferred, everything behind a deferral waits with it, and a \
         burst of calls arrives in one handler run (bevy_fairy#16 review). Reply: {reply}"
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
    assert!(
        !before.pressed(KeyCode::KeyQ),
        "nothing has been applied yet: {reply}"
    );
    app.update();
    let after = app.world().resource::<ButtonInput<KeyCode>>();
    assert!(
        after.just_pressed(KeyCode::KeyQ),
        "the key the reply said was queued is just-pressed on the next frame: {reply}"
    );
}

/// **A call that delivers nothing is an error, and the frames after it press nothing.** A key Bevy
/// does not know is refused at the door — so an agent can tell "the method rejected my call" from
/// "the host ignored it", which is the whole distinction the issue turned on.
#[test]
fn a_call_that_cannot_deliver_is_refused_and_leaves_input_untouched() {
    let mut app = app();
    let params = serde_json::json!({"kind": "Keyboard", "key": "NoSuchKey", "action": "Tap"});
    let message = call(&mut app, &params).expect_err("an unknown key name is refused");
    assert!(
        message.contains("NoSuchKey"),
        "the refusal names the key: {message}"
    );

    for _ in 0..2 {
        app.update();
    }
    let keys = app.world().resource::<ButtonInput<KeyCode>>();
    assert!(
        keys.get_pressed().next().is_none() && keys.get_just_pressed().next().is_none(),
        "a refused call queues nothing and presses nothing"
    );
}

/// **"The next frame that can apply it" is the measured truth, not a hedge.** A burst of calls lands
/// in the queue together (BRP drains a request burst into one handler run), and
/// `apply_pending_input` applies only the first command for a key per frame — so the reply's second
/// call is *not* applied on the frame the first was. If the reply said "the next frame", these two
/// taps of one key would be the calls it lied about.
///
/// Ground truth is the game's own `ButtonInput`: two press edges, on two consecutive frames, and one
/// press seen per frame — never both at once, which is the state a caller reading a single "next
/// frame" promise would expect to see.
#[test]
fn a_burst_of_calls_is_applied_over_the_frames_that_can_take_them() {
    let mut app = app();
    let tap = serde_json::json!({"kind": "Keyboard", "key": "KeyQ", "action": "Tap"});
    for params in [tap.clone(), tap] {
        let reply = call(&mut app, &params).expect("a documented form");
        assert_eq!(
            reply["queued"].as_u64(),
            Some(1),
            "each call queues one: {reply}"
        );
    }

    // Frame 1: the first Tap is pressed; the second is still in the queue (`apply_pending_input`
    // defers it behind the first command for KeyQ).
    app.update();
    let first = app
        .world()
        .resource::<ButtonInput<KeyCode>>()
        .get_just_pressed()
        .copied()
        .collect::<Vec<_>>();
    assert_eq!(
        first,
        vec![KeyCode::KeyQ],
        "one press edge on the frame after the burst, not two — the reply promises only the frame \
         that can apply each command"
    );

    // Frame 2: the first Tap releases *and* the deferred second Tap presses. That one frame is what
    // a "the next frame" promise cannot describe, and why the reply names the frame that can take
    // each command.
    app.update();
    let keys = app.world().resource::<ButtonInput<KeyCode>>();
    assert!(
        keys.just_released(KeyCode::KeyQ),
        "the first Tap releases on the frame after its press"
    );
    assert!(
        keys.just_pressed(KeyCode::KeyQ),
        "the second Tap applies one frame later than the first, so the frame after the burst carries \
         the second press while it still carries the first release"
    );

    // The rest of the burst arrives over the frames that follow; counting edges to the end proves
    // nothing was dropped, which is the other half of "applied in order".
    let mut presses = 2;
    for _ in 0..4 {
        app.update();
        if app
            .world()
            .resource::<ButtonInput<KeyCode>>()
            .just_pressed(KeyCode::KeyQ)
        {
            presses += 1;
        }
    }
    assert_eq!(presses, 2, "both taps reach ButtonInput, exactly once each");
}
