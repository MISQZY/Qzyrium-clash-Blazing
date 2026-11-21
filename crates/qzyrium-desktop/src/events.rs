#[derive(Debug)]
pub enum AppEvent {
    EvaluateScript(String),
    DragWindow,
    Minimize,
    Maximize,
    Close,
    Quit,
}
