//! What writes. A model that got no answer asks again, so every tool finds what an earlier call
//! made and leaves it alone. Nothing here deletes.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use super::library::{ArticleRow, HighlightRow, no_such_article};
use super::{Caller, Effect, Tool, text, that_fit};
use crate::api::types::{ErrorCode, Location};
use crate::api::validate;
use crate::error::{Error, Result};
use crate::now_ms;
use crate::store::{self, DocumentEdit};

const MAX_ARTICLES: usize = 50;

/// Where a person keeps an article. Nothing goes back to `feed`, where it would be removed.
#[derive(Clone, Copy, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Shelf {
    Inbox,
    Later,
    Archive,
}

impl From<Shelf> for Location {
    fn from(shelf: Shelf) -> Self {
        match shelf {
            Shelf::Inbox => Self::Inbox,
            Shelf::Later => Self::Later,
            Shelf::Archive => Self::Archive,
        }
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateArticles {
    /// The `article_id` of each, 1 to 50.
    #[schema(min_items = 1, max_items = 50)]
    article_ids: Vec<Uuid>,
    /// Where to move them.
    #[schema(inline, nullable = false)]
    location: Option<Shelf>,
    /// Mark them as opened, or with `false` as not opened.
    #[schema(nullable = false)]
    seen: Option<bool>,
    /// Tags to add to what they have.
    #[serde(default)]
    add_tags: Vec<String>,
    /// Tags to take off.
    #[serde(default)]
    remove_tags: Vec<String>,
}

impl Tool for UpdateArticles {
    const NAME: &'static str = "update_articles";
    const TITLE: &'static str = "Move, mark or tag articles";
    const DESCRIPTION: &'static str = "\
Moves articles to `inbox`, `later` or `archive`, marks them as opened or not, and adds or removes \
tags. All of it goes for every article given. What is not mentioned stays as it is. Archiving is \
how to put an article away, since nothing can be deleted here.";
    const EFFECT: Effect = Effect::Changes;

    async fn run(self, caller: Caller) -> Result<String> {
        #[derive(Serialize)]
        struct Updated {
            articles: Vec<ArticleRow>,
            #[serde(skip_serializing_if = "Vec::is_empty")]
            not_found: Vec<Uuid>,
            /// Only if the rows of some did not fit in the answer.
            #[serde(skip_serializing_if = "Option::is_none")]
            also_updated: Option<usize>,
        }
        if !(1..=MAX_ARTICLES).contains(&self.article_ids.len()) {
            return Err(Error::invalid(format!(
                "give 1 to {MAX_ARTICLES} article_ids"
            )));
        }
        let edit = DocumentEdit {
            location: self.location.map(Location::from),
            seen: self.seen,
            add_tags: validate::tags(self.add_tags)?,
            remove_tags: self
                .remove_tags
                .iter()
                .map(|tag| tag.trim().to_owned())
                .collect(),
        };
        let user = caller.user;
        let (documents, not_found) = caller
            .app
            .store
            .write(move |tx| {
                let (mut documents, mut not_found) = (Vec::new(), Vec::new());
                for id in self.article_ids {
                    match store::edit_document(tx, user, id, &edit, now_ms()) {
                        Ok(document) => documents.push(document),
                        Err(err) if err.code == ErrorCode::NotFound => not_found.push(id),
                        Err(err) => return Err(err),
                    }
                }
                Ok((documents, not_found))
            })
            .await?;
        let updated = documents.len();
        let (articles, _) = that_fit(documents.into_iter().map(ArticleRow::from).collect())?;
        text(&Updated {
            also_updated: Some(updated - articles.len()).filter(|unshown| *unshown > 0),
            articles,
            not_found,
        })
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AddHighlight {
    /// The article the words are in.
    article_id: Uuid,
    /// The words, copied exactly from one paragraph of the text that `read_article` returns.
    quote: String,
    /// What the person thinks about them.
    #[serde(default)]
    note: String,
    /// Tags for the highlight.
    #[serde(default)]
    tags: Vec<String>,
}

fn note_of(note: &str) -> Result<&str> {
    validate::text_at_most("the note", note, validate::MAX_NOTE_CHARS)?;
    Ok(note.trim())
}

impl Tool for AddHighlight {
    const NAME: &'static str = "add_highlight";
    const TITLE: &'static str = "Highlight words in an article";
    const DESCRIPTION: &'static str = "\
Highlights words in an article, with a note and tags if given. The words must be in the article, \
within one paragraph, or nothing is made. If they are highlighted already, `already_there` is \
true, and the note and tags are added to that highlight.";
    const EFFECT: Effect = Effect::Adds;

    async fn run(self, caller: Caller) -> Result<String> {
        #[derive(Serialize)]
        struct Added {
            #[serde(flatten)]
            highlight: HighlightRow,
            already_there: bool,
        }
        validate::text_at_most("the quote", &self.quote, validate::MAX_QUOTE_CHARS)?;
        let quote = self.quote.trim().to_owned();
        let note = note_of(&self.note)?.to_owned();
        let tags = validate::tags(self.tags)?;
        let (user, article) = (caller.user, self.article_id);
        let made = caller
            .app
            .store
            .write(move |tx| {
                store::highlight_words(tx, user, article, &quote, &note, &tags, now_ms())
            })
            .await
            .map_err(|err| match err.code {
                ErrorCode::NotFound => no_such_article(),
                _ => err,
            })?;
        let (highlight, created) = made.ok_or_else(|| {
            Error::invalid(
                "the article does not have these words, so nothing was highlighted; copy them \
                 exactly, from one paragraph of what read_article returns",
            )
        })?;
        text(&Added {
            highlight: highlight.into(),
            already_there: !created,
        })
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AnnotateHighlight {
    /// The `highlight_id` from a list or a search.
    highlight_id: Uuid,
    /// Text to add below the note that is there.
    #[serde(default)]
    add_note: String,
    /// Tags to add to what it has.
    #[serde(default)]
    add_tags: Vec<String>,
}

impl Tool for AnnotateHighlight {
    const NAME: &'static str = "annotate_highlight";
    const TITLE: &'static str = "Add to a highlight";
    const DESCRIPTION: &'static str = "\
Adds a note or tags to a highlight. What the person wrote stays, and the new text goes below it. \
Adding the text that is last there already changes nothing.";
    const EFFECT: Effect = Effect::Adds;

    async fn run(self, caller: Caller) -> Result<String> {
        let note = note_of(&self.add_note)?.to_owned();
        let tags = validate::tags(self.add_tags)?;
        let (user, id) = (caller.user, self.highlight_id);
        let highlight = caller
            .app
            .store
            .write(move |tx| store::annotate_highlight(tx, user, id, &note, &tags, now_ms()))
            .await
            .map_err(|err| match err.code {
                ErrorCode::NotFound => Error::invalid("there is no highlight with this id"),
                _ => err,
            })?;
        text(&HighlightRow::from(highlight))
    }
}
