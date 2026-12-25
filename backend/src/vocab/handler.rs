//! The HTTP surface of the vocabulary study.
//!
//! Everything here is translation between the wire and the services
//! ([`DictionaryService`], [`task`], [`results`], [`stats`]); no rule lives in
//! this file.
//!
//! | Method   | Path                              | Permission                 | Does |
//! |----------|-----------------------------------|----------------------------|------|
//! | `GET`    | `/vocab/dictionaries`             | `vocab:dictionary:view`    | The built-in dictionaries, and the one asking's own. |
//! | `POST`   | `/vocab/dictionaries`             | `vocab:dictionary:manage`  | Builds one out of a list of words. |
//! | `GET`    | `/vocab/dictionaries/{id}/words`  | `vocab:dictionary:view`    | One page of a dictionary's words. |
//! | `POST`   | `/vocab/dictionaries/{id}/mine`   | `vocab:dictionary:view`    | Puts it among the one asking's. |
//! | `PATCH`  | `/vocab/dictionaries/{id}/mine`   | `vocab:dictionary:view`    | Changes the daily goal, or which one is current. |
//! | `DELETE` | `/vocab/dictionaries/{id}/mine`   | `vocab:dictionary:view`    | Takes it out of the one asking's. |
//! | `DELETE` | `/vocab/dictionaries/{id}`        | `vocab:dictionary:manage`  | Deletes one the one asking built. |
//! | `GET`    | `/vocab/study`                     | `vocab:study:view`         | Today's task, with the words still to be passed without generating content. |
//! | `GET`    | `/vocab/words/{id}`                | `vocab:study:view`         | A word on its own: its meanings and its example sentence. |
//! | `POST`   | `/vocab/tasks/{id}/results`        | `vocab:study:view`         | Tells how a word of the task went. |
//! | `GET`    | `/vocab/overview`                   | `vocab:study:view`         | The numbers the home page shows, all at once. |
//! | `GET`    | `/vocab/stats`                      | `vocab:stats:view`         | The numbers the statistics page shows. |
//! | `GET`    | `/vocab/stats/days?from=&to=`       | `vocab:stats:view`         | What was done on each day of a stretch. |
//! | `GET`    | `/vocab/stats/days/{date}`          | `vocab:stats:view`         | What was done on a day, under each dictionary. |
//!
//! A dictionary a user built is theirs alone. Asked for by anybody else,
//! every one of these answers 404; the interface document says so once for
//! all.

use std::sync::Arc;

use axum::{
    Json,
    extract::{Extension, FromRequestParts, Path, Query, State},
    http::{Method, request::Parts},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use utoipa::IntoParams;

use crate::{
    audit::middleware::Subject,
    auth::extract::CurrentUser,
    error::{AppError, RefusalDetail},
    middleware::request_id::RequestId,
    permission::seed::{
        VOCAB_DICTIONARY_MANAGE, VOCAB_DICTIONARY_VIEW, VOCAB_STATS_VIEW, VOCAB_STUDY_VIEW,
    },
    response::{Api, ApiEnvelope, error_response},
    routes::{Routes, docs::Nothing},
    shared::pagination::{PageRequest, PageResponse, Paging},
    state::AppState,
    vocab::{
        detail,
        dictionaries::DictionaryService,
        domain,
        domain::{
            VocabAddMine, VocabCreateDictionary, VocabCreateDictionaryView, VocabDayRange,
            VocabDayRow, VocabDayView, VocabDictionariesView, VocabDictionaryView,
            VocabOverviewView, VocabPatchMine, VocabResultRequest, VocabResultView, VocabStatsView,
            VocabStudyView, VocabWordListView, VocabWordView,
        },
        results, stats, task,
    },
};

/// The routes, from the API prefix. [`Routes`] applies the guards and writes
/// the changes down as they are registered.
pub fn routes(state: Arc<AppState>) -> Routes {
    Routes::new(state)
        .guarded(Method::GET, "/vocab/dictionaries", VIEW, catalogue)
        .written(
            Method::POST,
            "/vocab/dictionaries",
            MANAGE,
            "vocab",
            "create_dictionary",
            create,
        )
        .guarded(Method::GET, "/vocab/dictionaries/{id}/words", VIEW, words)
        .written(
            Method::POST,
            "/vocab/dictionaries/{id}/mine",
            VIEW,
            "vocab",
            "add_dictionary",
            add,
        )
        .written(
            Method::PATCH,
            "/vocab/dictionaries/{id}/mine",
            VIEW,
            "vocab",
            "update_my_dictionary",
            update,
        )
        .written(
            Method::DELETE,
            "/vocab/dictionaries/{id}/mine",
            VIEW,
            "vocab",
            "remove_dictionary",
            remove,
        )
        .written(
            Method::DELETE,
            "/vocab/dictionaries/{id}",
            MANAGE,
            "vocab",
            "delete_dictionary",
            delete,
        )
        .guarded(Method::POST, "/vocab/voice", STUDY, super::voice::read)
        .guarded(Method::GET, "/vocab/study", STUDY, study)
        .guarded(Method::GET, "/vocab/words/{id}", STUDY, word)
        .guarded(
            Method::POST,
            "/vocab/tasks/{id}/elapsed",
            STUDY,
            super::elapsed::update,
        )
        .guarded(Method::POST, "/vocab/tasks/{id}/results", STUDY, result)
        .guarded(Method::GET, "/vocab/overview", STUDY, overview)
        .guarded(Method::GET, "/vocab/stats", STATS, statistics)
        .guarded(Method::GET, "/vocab/stats/days", STATS, days)
        .guarded(Method::GET, "/vocab/stats/days/{date}", STATS, day)
}

const VIEW: &str = VOCAB_DICTIONARY_VIEW;
const MANAGE: &str = VOCAB_DICTIONARY_MANAGE;
#[derive(Deserialize)]
pub(crate) struct StudyOptions {
    smart: Option<bool>,
    review: Option<bool>,
}
const STUDY: &str = VOCAB_STUDY_VIEW;
const STATS: &str = VOCAB_STATS_VIEW;

/// Tells the operation log what dictionary the path names, before anything
/// else, so that a request that comes to nothing is written down too, against
/// what it asked for. Only a well-formed number is worth naming: anything
/// else is not a dictionary, and is not put in the record.
fn named(subject: &Subject, id: &str) {
    if let Ok(number) = uuid::Uuid::parse_str(id) {
        subject.name(format!("dictionary:{number}"));
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/vocab/dictionaries",
    operation_id = "list_vocab_dictionaries",
    tag = "vocab",
    summary = "词典库",
    description = "词库里的九本内置词典在 `builtin`；我加入过的（内置的和自己建的）在 `mine`，按加入的先后排。\
        每本词典的 `mine` 是我对它的设置，没加过的是 `null`：`per_day` 是每天学几个新词，`learned` 是我在这本词典里已经有卡片的词数。\
        我的词典里至多一本的 `is_current` 为 `true`；一本都没有时全是 `false`。",
    extensions(("x-required-permission" = json!(VIEW))),
    responses((status = OK, description = "内置的词典，和我的词典。", body = ApiEnvelope<VocabDictionariesView>)),
)]
pub(crate) async fn catalogue(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
) -> Response {
    api.result(DictionaryService::new(state).catalogue(user.user_id).await)
}

#[utoipa::path(
    post,
    path = "/api/v1/vocab/dictionaries",
    operation_id = "create_vocab_dictionary",
    tag = "vocab",
    summary = "新建一本自己的词典",
    description = "把一份词表变成一本词典，并加进我的词典（之前一本都没有时，它就是当前词典）。\
        词表里的词先到词库里找，找不到的新建进词库：新建的词没有释义和例句。\
        回应里的 `matched` 是词库里找到的、`created` 是新建的、`duplicates` 是因重复去掉的，各多少。\
        一个小时最多建 10 本。",
    request_body = VocabCreateDictionary,
    extensions(("x-required-permission" = json!(MANAGE))),
    responses(
        (status = CREATED, description = "建好了，已经在我的词典里。", body = ApiEnvelope<VocabCreateDictionaryView>),
        (status = BAD_REQUEST, description = "名字、说明或词表不合规则；`data.field` 说的是哪一个。", body = ApiEnvelope<RefusalDetail>),
        (status = TOO_MANY_REQUESTS, description = "这一个小时建的够多了（`RATE_LIMITED`）。`data.retry_after_secs` 说还要等多久。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn create(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    Extension(subject): Extension<Subject>,
    Json(request): Json<VocabCreateDictionary>,
) -> Response {
    let made = DictionaryService::new(state)
        .create(user.user_id, request)
        .await;
    // A dictionary that has just been built is named by the number it got:
    // before that there was nothing to name, and the record says only that a
    // dictionary was asked for.
    if let Ok(made) = &made {
        subject.name(format!("dictionary:{}", made.dictionary.id));
    }
    api.created(made)
}

#[utoipa::path(
    get,
    path = "/api/v1/vocab/dictionaries/{id}/words",
    operation_id = "list_vocab_dictionary_words",
    tag = "vocab",
    summary = "一本词典的词表",
    description = "按学习的顺序，一页一页地给。只有内置词典和我自己的词典能看；别人的自建词典和不存在的一样，是 404。",
    params(
        ("id" = String, Path, description = "词典的编号"),
        Paging,
    ),
    extensions(("x-required-permission" = json!(VIEW))),
    responses(
        (status = OK, description = "这一页的词。", body = ApiEnvelope<PageResponse<VocabWordListView>>),
        (status = NOT_FOUND, description = "没有这本词典，或者它不是我的。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn words(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    page: PageRequest,
) -> Response {
    api.result(
        DictionaryService::new(state)
            .words(user.user_id, &id, &page)
            .await,
    )
}

#[utoipa::path(
    post,
    path = "/api/v1/vocab/dictionaries/{id}/mine",
    operation_id = "add_vocab_dictionary_to_mine",
    tag = "vocab",
    summary = "把词典加进我的词典",
    description = "加进来的第一本是当前词典；之后加的不抢。重复加是 409。",
    params(("id" = String, Path, description = "词典的编号")),
    request_body = VocabAddMine,
    extensions(("x-required-permission" = json!(VIEW))),
    responses(
        (status = CREATED, description = "加进来了。", body = ApiEnvelope<VocabDictionaryView>),
        (status = BAD_REQUEST, description = "`per_day` 不在 1 到 100 之间。", body = ApiEnvelope<RefusalDetail>),
        (status = CONFLICT, description = "已经在我的词典里了。", body = ApiEnvelope<RefusalDetail>),
        (status = NOT_FOUND, description = "没有这本词典，或者它不是我的。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn add(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Extension(subject): Extension<Subject>,
    Json(request): Json<VocabAddMine>,
) -> Response {
    named(&subject, &id);
    api.created(
        DictionaryService::new(state)
            .add(user.user_id, &id, request.per_day)
            .await,
    )
}

#[utoipa::path(
    patch,
    path = "/api/v1/vocab/dictionaries/{id}/mine",
    operation_id = "update_my_vocab_dictionary",
    tag = "vocab",
    summary = "改我对这本词典的设置",
    description = "改每天学几个新词（`per_day`），或者把它设为当前词典（`make_current: true`，原来当前的那本不再是）。\
        `make_current: false` 用在当前词典上，就不再有当前词典；用在别的词典上，没有影响。没写的字段不变。",
    params(("id" = String, Path, description = "词典的编号")),
    request_body = VocabPatchMine,
    extensions(("x-required-permission" = json!(VIEW))),
    responses(
        (status = OK, description = "改好了。", body = ApiEnvelope<VocabDictionaryView>),
        (status = BAD_REQUEST, description = "`per_day` 不在 1 到 100 之间。", body = ApiEnvelope<RefusalDetail>),
        (status = NOT_FOUND, description = "没有这本词典，或者它不在我加过的里面。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn update(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Extension(subject): Extension<Subject>,
    Json(request): Json<VocabPatchMine>,
) -> Response {
    named(&subject, &id);
    api.result(
        DictionaryService::new(state)
            .update(user.user_id, &id, &request)
            .await,
    )
}

#[utoipa::path(
    delete,
    path = "/api/v1/vocab/dictionaries/{id}/mine",
    operation_id = "remove_vocab_dictionary_from_mine",
    tag = "vocab",
    summary = "把词典移出我的词典",
    description = "移出去的是当前词典的话，之后没有当前词典，别的词典不会顶上来。\
        自己建的词典只存在于我的词典里，移出去就是删掉了。",
    params(("id" = String, Path, description = "词典的编号")),
    extensions(("x-required-permission" = json!(VIEW))),
    responses(
        (status = OK, description = "移出去了。", body = ApiEnvelope<Nothing>),
        (status = NOT_FOUND, description = "没有这本词典，或者它不在我加过的里面。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn remove(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Extension(subject): Extension<Subject>,
) -> Response {
    named(&subject, &id);
    api.result(
        DictionaryService::new(state)
            .remove(user.user_id, &id)
            .await,
    )
}

#[utoipa::path(
    delete,
    path = "/api/v1/vocab/dictionaries/{id}",
    operation_id = "delete_vocab_dictionary",
    tag = "vocab",
    summary = "删除一本自己建的词典",
    description = "只有建它的人能删。内置词典删不了（409）。",
    params(("id" = String, Path, description = "词典的编号")),
    extensions(("x-required-permission" = json!(MANAGE))),
    responses(
        (status = OK, description = "删掉了。", body = ApiEnvelope<Nothing>),
        (status = CONFLICT, description = "内置词典不能删除。", body = ApiEnvelope<RefusalDetail>),
        (status = NOT_FOUND, description = "没有这本词典，或者它不是我建的。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn delete(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Extension(subject): Extension<Subject>,
) -> Response {
    named(&subject, &id);
    api.result(
        DictionaryService::new(state)
            .delete(user.user_id, &id)
            .await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/vocab/study",
    operation_id = "open_vocab_study", params(("smart"=Option<bool>, Query,description="智能学习只取当前词典的复习词，并返回记忆记录"),("review"=Option<bool>, Query,description="true 仅复习到期词，false 仅学新词，不传则兼容旧任务")),
    tag = "vocab",
    summary = "今天要学的一组词",
    description = "当前词典今天有一份没学完的任务，就接着学它；没有，或者今天的都学完了，就生成一份新的。\
        新的任务：从当前词典取每日目标数的新词（这个人已经有卡片的词跳过），加上到期的复习（智能模式只复习当前词典）——最多每日目标的 3 倍，当前词典的词在前、到期早的在前。一份任务的词单生成后不再变。\
        `queue` 是这份任务里还没通过的词，按顺序：新词在前，复习在后。`kind` 是 `new`（新词）、`review`（到期的复习）、`relearn`（这一组里没通过、再练一遍）。\
        `tried` 是这份任务里已经有记录的每一个词，第一次敲的在前；`clean` 说它第一次就通过了、一个字母没错——页面刷新过或者离开又回来，总结里的“一次敲对”靠它算全。\
        复习队列为空时 409（NO_DUE_REVIEWS），没有当前词典时 409（`NO_CURRENT_DICTIONARY`）；当前词典的新词都学过、今天也没有到期的复习时 409（`NOTHING_TO_STUDY`），不建空的任务。\
        还没有例句的词，回应里 `sentence_en` 是 `null`，只读取词库已有内容。",
    extensions(("x-required-permission" = json!(STUDY))),
    responses(
        (status = OK, description = "这份任务、它还没通过的词，和已经敲过的每一个词第一次敲得怎么样。", body = ApiEnvelope<VocabStudyView>),
        (status = CONFLICT, description = "没有当前词典（`NO_CURRENT_DICTIONARY`），或者没有词可学（`NOTHING_TO_STUDY`）。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn study(
    Query(query): Query<StudyOptions>,
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
) -> Response {
    api.result(
        task::open(
            &state,
            user.user_id,
            query.smart.unwrap_or(false) || query.review.is_some(),
            query.review,
        )
        .await,
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/vocab/words/{id}",
    operation_id = "show_vocab_word",
    tag = "vocab",
    summary = "一个词的详情",
    description = "词、音标、释义、英文释义、例句和例句的中文。未收录的例句为空，不会触发生成。只有内置词典和我自己的词典里的词能看，别的和不存在的一样，是 404。",
    params(("id" = String, Path, description = "词的编号", example = "1")),
    extensions(("x-required-permission" = json!(STUDY))),
    responses(
        (status = OK, description = "这个词。", body = ApiEnvelope<VocabWordView>),
        (status = NOT_FOUND, description = "没有这个词，或者它不在我能看的词典里。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn word(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    // A path that is no number names no word: there is nothing there.
    let Ok(id) = id.trim().parse::<i64>() else {
        return api.error(AppError::not_found("没有这个词"));
    };
    api.result(detail::shown(&state, user.user_id, id).await)
}

#[utoipa::path(
    post,
    path = "/api/v1/vocab/tasks/{id}/results",
    operation_id = "record_vocab_result",
    tag = "vocab",
    summary = "一个词有了结果",
    description = "页面只说发生了什么（敲错几次、有没有点“不认识”、用了多久），服务器判定质量分、按 SM-2 安排卡片、更新任务和当天的统计，回应任务现在的样子。\
        智能学习结束按每个词汇总提交一次，fsrs_minutes 指定复习间隔。相同 `attempt_id` 重发，什么都不改，只回现在的进度。\
        通过只在这个词第一次通过时加一；每个词都有了一次结果，这份任务就算走完（`finished`），之后交上来的“再练一遍”结果照收。\
        “不认识”记 3 次错误；`ms_spent` 服务器上每个词封顶（默认 120 秒）。",
    params(("id" = String, Path, description = "任务的编号")),
    request_body = VocabResultRequest,
    extensions(("x-required-permission" = json!(STUDY))),
    responses(
        (status = OK, description = "这个任务现在的样子，和这个词的质量分、是否通过、下一次到期的日子。", body = ApiEnvelope<VocabResultView>),
        (status = BAD_REQUEST, description = "`attempt_id` 不是 UUID、`wrong_count` 不在 0 到 255 之间、`ms_spent` 是负数；`data.field` 说的是哪一个。", body = ApiEnvelope<RefusalDetail>),
        (status = CONFLICT, description = "这个词不在这份任务里（`WORD_NOT_IN_TASK`）；这份任务收下的结果已经够多了（`TOO_MANY_RESULTS`）。", body = ApiEnvelope<RefusalDetail>),
        (status = NOT_FOUND, description = "没有这份任务，或者它不是你的。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn result(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(request): Json<VocabResultRequest>,
) -> Response {
    api.result(results::record(&state, user.user_id, &id, request).await)
}

#[utoipa::path(
    get,
    path = "/api/v1/vocab/overview",
    operation_id = "show_vocab_overview",params(("smart"=Option<bool>, Query,description="只计算当前词典本组要复习的词")),
    tag = "vocab",
    summary = "首页要的数，一次给全",
    description = "当前词典（没有就是 `null`，这时 `per_day` 是默认的每日目标）、它还剩多少新词 `new_words_left`、\
        它今天没学完的那份任务 `task`（没有就是 `null`；**只是看，不生成任务**）、它今天学完了几组 `sets_finished_today`、\
        它今天没记住的词数 `unpassed_today`（这些词下一组会再出现）、它在今天的合计 `today_for_current`。\
        另有所有词典共用的数：到期的复习数 `due_review_count`（不设上限）、今天的合计 `today`、累计天数 `total_days`、累计合计 `total`、\
        学过的词数 `words_learned`、我的词典 `mine`（和词典库一样）、对话练习今天和累计的局数 `dialogue`。\
        `today_for_current` 是 `task` 这一份所属词典名下今天所有的合计（学完的那几组也在里面）。",
    extensions(("x-required-permission" = json!(STUDY))),
    responses((status = OK, description = "首页要的数。", body = ApiEnvelope<VocabOverviewView>)),
)]
pub(crate) async fn overview(
    Query(query): Query<StudyOptions>,
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
) -> Response {
    api.result(stats::overview(&state, user.user_id, query.smart.unwrap_or(false)).await)
}

#[utoipa::path(
    get,
    path = "/api/v1/vocab/stats",
    operation_id = "show_vocab_stats",
    tag = "vocab",
    summary = "学习统计",
    description = "今天的合计 `today`、累计的合计 `total`、有通过记录的天数 `total_days`、学过的词数 `words_learned`（有卡片的词，每个算一个），\
        我的词典里每一本的进度 `dictionaries`（学过几个、今天到期几个），和对话练习今天和累计的局数 `dialogue`。",
    extensions(("x-required-permission" = json!(STATS))),
    responses((status = OK, description = "统计的数。", body = ApiEnvelope<VocabStatsView>)),
)]
pub(crate) async fn statistics(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
) -> Response {
    api.result(stats::statistics(&state, user.user_id).await)
}

/// `?from=2026-12-01&to=2026-12-31`, as a query string is read. The days are
/// read as written here, then held to their rules by [`VocabDayRange::parse`].
#[derive(Debug, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct VocabDays {
    /// 开始的一天，`YYYY-MM-DD`。
    #[param(example = "2026-12-01")]
    #[serde(default)]
    pub from: Option<String>,
    /// 结束的一天，含这一天。和 `from` 最多隔 366 天（两端都算）。
    #[param(example = "2026-12-31")]
    #[serde(default)]
    pub to: Option<String>,
}

impl<S: Send + Sync> FromRequestParts<S> for VocabDayRange {
    /// Always a finished response in the standard envelope.
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let asked = Query::<VocabDays>::from_request_parts(parts, state)
            .await
            .map_err(|_| refused(parts, AppError::validation("query", "查询参数的格式有误")))?;
        let days = VocabDayRange::parse(
            asked.from.as_deref().map(str::trim),
            asked.to.as_deref().map(str::trim),
        );
        days.map_err(|error| refused(parts, error))
    }
}

/// The validation error as a response in the standard envelope, with the
/// request's own ID.
fn refused(parts: &Parts, error: AppError) -> Response {
    let request_id = parts
        .extensions
        .get::<RequestId>()
        .map(|id| id.0.as_str())
        .unwrap_or("");
    error_response(request_id, &error).into_response()
}

#[utoipa::path(
    get,
    path = "/api/v1/vocab/stats/days",
    operation_id = "list_vocab_stats_days",
    tag = "vocab",
    summary = "一段日子里每一天的合计",
    description = "给月历用。两端都算；没有通过记录的日子不在列表里；一段日子里一个都没有就是空数组。\
        每一天一行：这一天在所有词典下的合计。",
    params(VocabDays),
    extensions(("x-required-permission" = json!(STATS))),
    responses(
        (status = OK, description = "这些天里学过的每一天。", body = ApiEnvelope<Vec<VocabDayView>>),
        (status = BAD_REQUEST, description = "缺一端、日期不是 `YYYY-MM-DD`、结束早于开始，或者跨度超过 366 天；`data.field` 说的是哪一个。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn days(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    stretch: VocabDayRange,
) -> Response {
    api.result(stats::days(&state, user.user_id, stretch).await)
}

#[utoipa::path(
    get,
    path = "/api/v1/vocab/stats/days/{date}",
    operation_id = "list_vocab_stats_of_a_day",
    tag = "vocab",
    summary = "某一天里每本词典的记录",
    description = "那一天在每本词典名下各一行，按那天学它们的先后。那天没学过就是空数组。",
    params(("date" = String, Path, description = "哪一天，`YYYY-MM-DD`", example = "2026-12-11")),
    extensions(("x-required-permission" = json!(STATS))),
    responses(
        (status = OK, description = "那天的记录。", body = ApiEnvelope<Vec<VocabDayRow>>),
        (status = NOT_FOUND, description = "路径里不是一个日期。", body = ApiEnvelope<RefusalDetail>),
    ),
)]
pub(crate) async fn day(
    api: Api,
    user: CurrentUser,
    State(state): State<Arc<AppState>>,
    Path(date): Path<String>,
) -> Response {
    // A path that is no date at all names no day: there is nothing there.
    let Some(day) = domain::day_named(&date) else {
        return api.error(AppError::not_found("没有这一天"));
    };
    api.result(stats::day(&state, user.user_id, day).await)
}
