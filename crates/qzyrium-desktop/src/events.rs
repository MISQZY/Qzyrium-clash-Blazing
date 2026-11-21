#[derive(Debug)]
pub enum AppEvent {
    EvaluateScript(String),
    Minimize,
    Maximize,
    Close,
    Quit,
}
