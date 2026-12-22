//! Learn from my fixes: after a paste, local-stt watches that text box for the words the user corrects,
//! and fixes that look like mishearings go into the Words list, so the next dictation gets them right.

pub mod fixes;
pub mod store;
pub mod watch;
