//! Which repository watch is current, and that the others end when it changes.
//!
//! A watch holds an inotify instance and one watch per directory of the worktree, drawn from a
//! budget the whole user shares. One that stayed alive until its repository next changed kept
//! all of that after every tab switch, until a large tree had taken the budget from everything
//! else on the machine.

use std::time::Duration;

use coral_app_lib::watcher::Watchers;

const LONG_ENOUGH: Duration = Duration::from_secs(5);

#[tokio::test]
async fn a_watch_ends_as_soon_as_another_takes_over() {
    let watchers = Watchers::default();
    let mut first = watchers.take_over();
    let ended = tokio::spawn(async move { first.ended().await });

    let _second = watchers.take_over();

    tokio::time::timeout(LONG_ENOUGH, ended)
        .await
        .expect("the first watch ended without its repository changing")
        .expect("the task ran");
}

#[tokio::test]
async fn a_watch_ends_when_watching_stops() {
    let watchers = Watchers::default();
    let mut only = watchers.take_over();
    let ended = tokio::spawn(async move { only.ended().await });

    watchers.stop();

    tokio::time::timeout(LONG_ENOUGH, ended)
        .await
        .expect("the watch ended when watching stopped")
        .expect("the task ran");
}

#[tokio::test]
async fn the_current_watch_goes_on() {
    let watchers = Watchers::default();
    let _older = watchers.take_over();
    let mut current = watchers.take_over();

    let went_on = tokio::time::timeout(Duration::from_millis(200), current.ended()).await;

    assert!(went_on.is_err(), "the current watch must not end");
}

/// The task a watch runs in is waiting on its turn long before anything takes over; a test
/// that took over before the task first ran never woke one that was waiting.
#[tokio::test]
async fn a_watch_already_waiting_ends_when_another_takes_over() {
    let watchers = Watchers::default();
    let mut first = watchers.take_over();
    let (waiting, is_waiting) = tokio::sync::oneshot::channel();
    let ended = tokio::spawn(async move {
        let _ = waiting.send(());
        first.ended().await;
    });
    is_waiting.await.unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;

    let _second = watchers.take_over();

    tokio::time::timeout(LONG_ENOUGH, ended)
        .await
        .expect("the waiting watch was woken")
        .expect("the task ran");
}

/// A tab opened and closed at once: the window stopped watching while the watch was still
/// finding its repository, and the watch, taking its turn only after that, went on.
#[test]
fn a_turn_taken_before_a_stop_is_no_longer_current() {
    let watchers = Watchers::default();
    let turn = watchers.take_over();
    assert!(turn.is_current());

    watchers.stop();

    assert!(!turn.is_current());
}
