//! The dictionaries: the catalogue, what a user keeps about them, and the
//! ones they build.
//!
//! - **What a user keeps** — adding a dictionary, the daily goal, which one
//!   is current, taking one away — is changed under the user's own lock
//!   ([`repository::hold`]), so two tabs asking at once take turns.
//! - **A dictionary a user built** lives in their list and nowhere else:
//!   building one puts it there, and taking it out deletes it. Nobody else is
//!   shown it, and for them it might as well not be there.
//! - **A list a user pastes** is matched against the pool of words first. A
//!   word the pool has is used as it is; the others are brought in, with no
//!   meaning and no sentence. The pool tells words
//!   apart the way the database orders text, without regard to capitalization
//!   or accents, so two spellings it takes for one word get one word — and
//!   one place in the dictionary.

use std::{collections::HashMap, sync::Arc};

use sqlx::{MySql, MySqlPool, Transaction};

use crate::{
    error::{AppError, AppResult},
    shared::pagination::{PageRequest, PageResponse},
    state::AppState,
    vocab::{
        create_limit::CreateLimit,
        domain::{
            Brought, CatalogueRow, DictionaryRow, NewDictionary, VocabCreateDictionary,
            VocabCreateDictionaryView, VocabDictionariesView, VocabDictionaryView, VocabMine,
            VocabPatchMine, VocabWordListView, VocabWordPage, checked_description, checked_name,
            checked_per_day, checked_words,
        },
        repository,
    },
};

pub struct DictionaryService {
    state: Arc<AppState>,
}

impl DictionaryService {
    pub fn new(state: Arc<AppState>) -> Self {
        Self { state }
    }

    /// The built-in dictionaries, and the dictionaries among the asking
    /// user's — the built-in ones they added, and their own.
    pub async fn catalogue(&self, user_id: i64) -> AppResult<VocabDictionariesView> {
        let builtin = repository::built_in(&self.state.db, user_id).await?;
        let mine = repository::mine(&self.state.db, user_id).await?;
        let studied = studied_by_dictionary(&self.state.db, user_id).await?;
        Ok(VocabDictionariesView {
            builtin: builtin.iter().map(|row| shown(row, &studied)).collect(),
            mine: mine.iter().map(|row| shown(row, &studied)).collect(),
        })
    }

    /// One page of a dictionary's words, in the order they are learned.
    pub async fn words(
        &self,
        user_id: i64,
        public_id: &str,
        page: &PageRequest,
    ) -> AppResult<VocabWordPage> {
        let dictionary = repository::visible(&self.state.db, public_id, user_id)
            .await?
            .ok_or_else(|| AppError::not_found("词典不存在"))?;
        let (rows, total) = repository::page_words(&self.state.db, dictionary.id, page).await?;
        let items = rows
            .iter()
            .map(VocabWordListView::of)
            .collect::<AppResult<Vec<_>>>()?;
        Ok(PageResponse::new(items, total, page))
    }

    /// Put a dictionary among the user's. The first one they have is the one
    /// they study now; one added after does not take its place.
    pub async fn add(
        &self,
        user_id: i64,
        public_id: &str,
        asked: Option<i64>,
    ) -> AppResult<VocabDictionaryView> {
        let per_day = checked_per_day(
            asked.unwrap_or_else(|| i64::from(self.state.config.vocab.per_day_default)),
        )?;
        let mut tx = self.held(user_id).await?;
        let dictionary = visible(&mut tx, public_id, user_id).await?;
        if repository::kept(&mut tx, user_id, dictionary.id)
            .await?
            .is_some()
        {
            return Err(AppError::conflict("这本词典已经在你的词典里了"));
        }
        let is_current = !repository::any_current(&mut tx, user_id).await?;
        repository::add(&mut tx, user_id, dictionary.id, per_day, is_current).await?;
        let learned = repository::learned_in(&mut tx, user_id, dictionary.id).await?;
        tx.commit().await.map_err(AppError::upstream)?;
        Ok(VocabDictionaryView::of(
            &dictionary,
            Some(VocabMine::kept(per_day, is_current, learned)),
        ))
    }

    /// Change what the user keeps about a dictionary: how many new words a
    /// task made of it holds, and whether it is the one they study now.
    pub async fn update(
        &self,
        user_id: i64,
        public_id: &str,
        asked: &VocabPatchMine,
    ) -> AppResult<VocabDictionaryView> {
        let per_day = asked.per_day.map(checked_per_day).transpose()?;
        let mut tx = self.held(user_id).await?;
        let dictionary = visible(&mut tx, public_id, user_id).await?;
        let Some(mine) = repository::kept(&mut tx, user_id, dictionary.id).await? else {
            return Err(AppError::not_found("这本词典不在你的词典里"));
        };
        // Left out is left alone.
        let per_day = per_day.unwrap_or(mine.per_day);
        let is_current = asked.make_current.unwrap_or(mine.is_current);
        if per_day != mine.per_day {
            repository::set_per_day(&mut tx, mine.id, per_day).await?;
        }
        // Being made the one studied now takes that from whichever was; being
        // made not so, when it was, leaves none.
        if is_current != mine.is_current {
            repository::make_current(&mut tx, user_id, is_current.then_some(mine.id)).await?;
        }
        let learned = repository::learned_in(&mut tx, user_id, dictionary.id).await?;
        tx.commit().await.map_err(AppError::upstream)?;
        Ok(VocabDictionaryView::of(
            &dictionary,
            Some(VocabMine::kept(per_day, is_current, learned)),
        ))
    }

    /// Take a dictionary out of the user's. One they built goes with it: it
    /// lived in their list and nowhere else. The current one going leaves
    /// none current.
    pub async fn remove(&self, user_id: i64, public_id: &str) -> AppResult<()> {
        let mut tx = self.held(user_id).await?;
        let dictionary = visible(&mut tx, public_id, user_id).await?;
        let Some(mine) = repository::kept(&mut tx, user_id, dictionary.id).await? else {
            return Err(AppError::not_found("这本词典不在你的词典里"));
        };
        repository::remove(&mut tx, mine.id).await?;
        if dictionary.owner_user_id == Some(user_id) {
            repository::mark_deleted(&mut tx, dictionary.id).await?;
        }
        tx.commit().await.map_err(AppError::upstream)?;
        Ok(())
    }

    /// Build a dictionary out of a list of words the user pasted, and put it
    /// among theirs: as the one they study now when they had none.
    pub async fn create(
        &self,
        user_id: i64,
        asked: VocabCreateDictionary,
    ) -> AppResult<VocabCreateDictionaryView> {
        let name = checked_name(&asked.name)?;
        let description = checked_description(&asked.description)?;
        let list = checked_words(
            &asked.words,
            self.state.config.vocab.custom_dictionary_max_words,
        )?;
        // Before anything is written, and only once the list is known to be
        // worth writing: a list that is refused costs no place.
        CreateLimit::from_state(&self.state).take(user_id).await?;

        let mut tx = self.held(user_id).await?;
        let spellings: Vec<String> = list.words.iter().map(|word| word.to_lowercase()).collect();
        let found = repository::find_words(&mut tx, &spellings).await?;
        let mut words: Vec<i64> = Vec::with_capacity(list.words.len());
        let mut matched = 0;
        let mut made = 0;
        let mut duplicates = i64::try_from(list.duplicates).expect("a list is never that long");
        for word in &list.words {
            let id = match found.iter().find(|row| row.lookup == word.to_lowercase()) {
                // The pool has it, written just so.
                Some(row) => {
                    matched += 1;
                    row.id
                }
                // The pool has no such word: it is brought in.
                None => match repository::bring_word(&mut tx, word).await? {
                    Brought::Made(id) => {
                        made += 1;
                        id
                    }
                    Brought::Found(id) => {
                        matched += 1;
                        id
                    }
                },
            };
            // Two spellings the pool takes for one word — `café` for `cafe`:
            // the second takes no place of its own.
            if words.contains(&id) {
                duplicates += 1;
            } else {
                words.push(id);
            }
        }
        let public_id = uuid::Uuid::now_v7().to_string();
        let word_count = i32::try_from(words.len()).expect("no dictionary holds two billion words");
        let id = repository::insert_dictionary(
            &mut tx,
            &NewDictionary {
                public_id: &public_id,
                name: &name,
                description: &description,
                owner_user_id: user_id,
                word_count,
            },
        )
        .await?;
        repository::place_words(&mut tx, id, &words).await?;
        let per_day = per_day_default(&self.state)?;
        let is_current = !repository::any_current(&mut tx, user_id).await?;
        repository::add(&mut tx, user_id, id, per_day, is_current).await?;
        tx.commit().await.map_err(AppError::upstream)?;
        let dictionary = DictionaryRow {
            id,
            public_id,
            name,
            description,
            category: String::new(),
            built_in_key: None,
            owner_user_id: Some(user_id),
            word_count,
        };
        Ok(VocabCreateDictionaryView {
            dictionary: VocabDictionaryView::of(
                &dictionary,
                Some(VocabMine::kept(per_day, is_current, 0)),
            ),
            matched,
            created: made,
            duplicates,
        })
    }

    /// Delete a dictionary the user built. The built-in ones stay.
    pub async fn delete(&self, user_id: i64, public_id: &str) -> AppResult<()> {
        let mut tx = self.held(user_id).await?;
        let dictionary = visible(&mut tx, public_id, user_id).await?;
        if dictionary.is_builtin() {
            return Err(AppError::conflict("内置词典不能删除"));
        }
        repository::mark_deleted(&mut tx, dictionary.id).await?;
        repository::remove_everywhere(&mut tx, dictionary.id).await?;
        tx.commit().await.map_err(AppError::upstream)?;
        Ok(())
    }

    /// A transaction that holds the user's changes to their dictionaries
    /// until it ends.
    async fn held(&self, user_id: i64) -> AppResult<Transaction<'static, MySql>> {
        let mut tx = self.state.db.begin().await.map_err(AppError::upstream)?;
        repository::hold(&mut tx, user_id).await?;
        Ok(tx)
    }
}

/// The dictionary `public_id` names, as `user_id` is allowed to see it, inside
/// a transaction. One that is not theirs to see is not found: whoever else's
/// it is, the answer is the same.
async fn visible(
    db: &mut Transaction<'_, MySql>,
    public_id: &str,
    user_id: i64,
) -> AppResult<DictionaryRow> {
    repository::visible_in(db, public_id, user_id)
        .await?
        .ok_or_else(|| AppError::not_found("词典不存在"))
}

/// How many words of each dictionary `user_id` has a card for, by the
/// dictionary's number.
async fn studied_by_dictionary(db: &MySqlPool, user_id: i64) -> AppResult<HashMap<i64, i64>> {
    Ok(repository::learned_by_dictionary(db, user_id)
        .await?
        .into_iter()
        .map(|row| (row.dictionary_id, row.learned))
        .collect())
}

/// A dictionary beside what the user keeps about it — nothing, when they do
/// not have it — and how far they are in it. Shown the same way wherever it
/// turns up.
pub fn shown(row: &CatalogueRow, studied: &HashMap<i64, i64>) -> VocabDictionaryView {
    let mine = match (row.per_day, row.is_current) {
        (Some(per_day), Some(is_current)) => Some(VocabMine::kept(
            per_day,
            is_current,
            learned(studied, row.dictionary.id),
        )),
        _ => None,
    };
    VocabDictionaryView::of(&row.dictionary, mine)
}

/// How many words of the dictionary the user has a card for, among what was
/// read: none, when the dictionary is not in it.
pub fn learned(studied: &HashMap<i64, i64>, dictionary_id: i64) -> i64 {
    studied.get(&dictionary_id).copied().unwrap_or(0)
}

/// The daily goal a dictionary starts with.
fn per_day_default(state: &AppState) -> AppResult<i32> {
    i32::try_from(state.config.vocab.per_day_default)
        .map_err(|_| AppError::bug("the default daily goal does not fit in its column"))
}
