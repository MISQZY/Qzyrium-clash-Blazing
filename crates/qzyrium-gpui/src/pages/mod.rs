pub mod connections;
pub mod dashboard;
pub mod logs;
pub mod profile_config;
pub mod profiles;
pub mod proxies;
pub mod rules;
pub mod settings;

use crate::AppState;
use gpui::{AppContext, Context, Entity, Subscription, Window};
use gpui_component::input::{InputEvent, InputState};

// Keep the query across page changes without retaining the input or its subscriptions.
fn search_field<T: 'static>(
    state: &Entity<AppState>,
    placeholder: String,
    query: &str,
    save: fn(&mut AppState, String),
    window: &mut Window,
    cx: &mut Context<T>,
) -> (Entity<InputState>, Subscription) {
    let input = cx.new(|cx| {
        let mut input = InputState::new(window, cx).placeholder(placeholder);
        if !query.is_empty() {
            input.set_value(query.to_owned(), window, cx);
        }
        input
    });
    let state = state.clone();
    let subscription = cx.subscribe(&input, move |_, input, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change) {
            let query = input.read(cx).value().to_string();
            state.update(cx, |s, cx| {
                save(s, query);
                cx.notify();
            });
        }
    });
    (input, subscription)
}
