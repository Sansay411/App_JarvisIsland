#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Button {
    Left,
    Right,
    Middle,
}

/// The user stopped the control session: input in progress ends at once.
static ABORTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_aborted(on: bool) {
    ABORTED.store(on, std::sync::atomic::Ordering::SeqCst);
}

pub fn aborted() -> bool {
    ABORTED.load(std::sync::atomic::Ordering::SeqCst)
}
