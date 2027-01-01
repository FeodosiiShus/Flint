#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionChange {
    /// The thread's first session is open.
    Started,
    /// Another conversation took the place of the last one, which stays to be
    /// resumed.
    Switched,
    /// A copy took the place of the last session, which nobody needs any more.
    Replaced,
}
