//! The projector a session runs with: the provider's own, with the model's notes marked as its own.

use std::{collections::HashMap, sync::Arc};

use nachalnik::{Content, ContextId, ContextItem, ContextKind, Projection, Projector};

/// The line a note the model wrote with the `context` tool goes out under.
///
/// note: a note is a reference, and a reference goes out as a message from the user, headed only
/// by its label. A model reading its own note there took it for the person repeating it: in one
/// session a model pinned a dozen findings, and opened the turn after each one by deciding that
/// the user was echoing its note back.
pub(crate) const NOTE: &str = "[a note you wrote with the `context` tool, not a message from the \
                               person you are working with]";

/// The provider's projector, with every note the model wrote headed by [`NOTE`].
///
/// note: done to the projection rather than to the note's content. The content is what `look`
/// shows and `revise` rewrites, so a heading kept in it would be rewritten away by the first
/// revision, and shown to the person as part of what the model wrote.
///
/// note: only a note whose content goes out. An elided one goes out as its marker, which already
/// says it is not a message.
pub(crate) struct Notes(pub(crate) Arc<dyn Projector>);

impl Projector for Notes {
    fn project(&self, items: &[Arc<ContextItem>]) -> Projection {
        let mut projection = self.0.project(items);
        // one message per included item, or there is no telling which message is the note's
        if projection.included.len() != projection.messages.len() {
            return projection;
        }

        let notes: HashMap<ContextId, &ContextItem> = items
            .iter()
            .filter(|item| is_note(item) && item.state.sends_content())
            .map(|item| (item.id, &**item))
            .collect();
        for (id, message) in projection.included.iter().zip(&mut projection.messages) {
            if !notes.contains_key(id) {
                continue;
            }
            let Some(text) = message.content.as_ref().and_then(Content::as_text) else {
                continue;
            };
            message.content = Some(Content::text(format!("{NOTE}\n{text}")));
        }

        projection
    }

    /// The provider's projector's name, since the heading changes no switch it names.
    fn name(&self) -> &'static str {
        self.0.name()
    }
}

/// Whether this item is a note the model wrote with the `context` tool.
fn is_note(item: &ContextItem) -> bool {
    matches!(item.kind, ContextKind::Reference) && item.source == "agent"
}
