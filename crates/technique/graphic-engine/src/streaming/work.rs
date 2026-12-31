//! Technique · streaming: what the engine is asked to do after an update, namely contents to load, requests to cancel
//! and contents to let go. It does not know how a content is loaded.

/// What the engine is asked to do after an update, `C` being the contents of the nodes
#[derive(Clone, Debug, PartialEq)]
pub struct Work<C> {
    /// Contents to load, the most wanted first
    pub load: Vec<Load>,
    /// The nodes whose request is no longer wanted, to cancel
    pub cancel: Vec<u32>,
    /// The nodes whose content was let go, past the budget or out of date. What the source caches of them may go too
    pub unload: Vec<u32>,
    /// The keys of the nodes whose children, read from their content, left the tree. The source lets go of what it read
    /// under them, before it reads anything else, and reads their content again when it is asked for again
    pub forgotten: Vec<u64>,
    /// The contents let go, those of `unload` and those a new content replaced. They are freed once the frame no longer
    /// draws them
    pub released: Vec<C>,
}

impl<C> Default for Work<C> {
    fn default() -> Self {
        Self {
            load: Vec::new(),
            cancel: Vec::new(),
            unload: Vec::new(),
            forgotten: Vec::new(),
            released: Vec::new(),
        }
    }
}

/// A content to load
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Load {
    /// The node, which the engine gives back with `Streaming::loaded` or `Streaming::failed`
    pub node: u32,
    /// The source's key of the node
    pub key: u64,
    /// Whether the host asks for it before the others. It is so for the first `URGENT_REQUESTS` of the view, and for the
    /// coarse nodes that will stand in for others
    pub urgent: bool,
}
