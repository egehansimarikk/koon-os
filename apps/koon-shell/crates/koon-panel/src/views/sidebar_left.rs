//! The sidebar on the left: a conversation with a language model
//! ([`koon_core::ai`]), the translator and the picture boards
//! ([`koon_core::boards`]). Nothing is asked for before the user does.

use std::cell::Cell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use futures::StreamExt;
use koon_core::ai::{self, Call, Choice, Format, Model, Part, Role, Turn};
use koon_core::boards::{self, BOARDS, Board, Post};
use koon_core::connect;
use koon_core::icons::{glyph, symbolic};
use koon_core::impulse::Options;
use koon_core::launch;
use koon_core::locale::text;
use koon_core::pictures::{self, Pixels};
use koon_core::services::{self, LANGUAGES};
use koon_core::ui::{Popover, refreshed, truncate};
use koon_m3::{Dispatch, Job, Task};
use slint::{Image, Model as _, PlatformError, SharedString, StyledText, VecModel};

use super::{View, blocking, quietly};
use crate::{
    BlockKind, BoardAnswer, BoardPicture, ChatBlock, ChatLine, LeftPage, LeftTab, LeftWords,
    Message, Panel, SIDEBAR, SidebarLeftWindow, Suggestion, apply_look,
};

/// Width when there is more to read.
pub const EXTENDED: u32 = 750;
/// Of what is beside the pictures of a board.
const AROUND: f32 = 57.;
/// Between pictures, and the lowest they may be.
const GAP: f32 = 5.;
const LOWEST: f32 = 200.;
/// Of the corners of a picture, `Look.round-small`.
const ROUND: f32 = 12.;
/// The pictures are made for screens up to this.
const SCALE: f32 = 1.5;
/// Pieces of an answer are shown together, this far apart.
const PIECES: Duration = Duration::from_millis(80);
/// Until tags are looked up.
const TAGS: Duration = Duration::from_millis(210);
/// Answers in a row that a model may ask for without the user.
const ROUNDS: u8 = 12;
/// Searches that are kept.
const ANSWERS: usize = 6;

const COMMANDS: [(&str, &str, &str); 10] = [
    (
        "/attach",
        "Attach a picture or PDF: /attach FILE",
        "Resim ya da PDF ekle: /attach DOSYA",
    ),
    ("/model", "Choose the model", "Modeli seç"),
    (
        "/tool",
        "What the model can use",
        "Modelin kullanabilecekleri",
    ),
    (
        "/prompt",
        "Use a prompt from ~/.config/koon/prompts",
        "~/.config/koon/prompts klasöründen bir yönerge kullan",
    ),
    (
        "/key",
        "Store the key of the model in the keyring",
        "Modelin anahtarını anahtarlıkta sakla",
    ),
    ("/save", "Save the conversation", "Sohbeti kaydet"),
    ("/load", "Open a saved conversation", "Kayıtlı sohbeti aç"),
    ("/clear", "Start again", "Baştan başla"),
    (
        "/temp",
        "How free the answers are, 0 to 2",
        "Yanıtların serbestliği, 0 ile 2 arası",
    ),
    (
        "/test",
        "Show how messages look",
        "Mesajların nasıl göründüğünü göster",
    ),
];

const BOARD_COMMANDS: [(&str, &str, &str); 3] = [
    ("/mode", "Choose the board", "Panoyu seç"),
    ("/clear", "Clear the list", "Listeyi temizle"),
    (
        "/next",
        "The next page of the last search",
        "Son aramanın sonraki sayfası",
    ),
];

const TOOLS: [(&str, &str, &str); 3] = [
    (
        "functions",
        "Settings and commands, each after you allow it",
        "Ayarlar ve komutlar; her biri senin iznine bağlı",
    ),
    ("search", "The web", "Web"),
    ("none", "Nothing", "Hiçbir şey"),
];

const SAMPLE: &str = "## A heading\nSome **bold**, *slanted* and `code` text with a \
[link](https://github.com).\n\n- One\n- Two\n\n```bash\necho \"Hello\"\n```\n\n| A | B |\n|---|---|\n| 1 | 2 |";

#[derive(Debug, Clone)]
pub enum Event {
    Gone,
    Tab(usize),
    Extend,
    Pin,
    Typed(String),
    Send(String),
    Stop,
    Attach,
    Attached(Option<PathBuf>),
    Detach,
    Clear,
    Suggest(usize),
    PickSuggestion(usize),
    Tags(u64, Vec<String>),
    CopyMessage(usize),
    CopyBlock(usize, usize),
    AskAgain(usize),
    Remove(usize),
    Edit(usize, bool),
    SaveEdit(usize, String),
    Source(usize),
    Thoughts(usize),
    Open(String),
    Decide(usize, bool),
    /// Pieces of the answer to a question.
    Heard(Vec<Part>),
    Answered(Box<Result<Turn, String>>),
    Did(Call, String),
    Started(Box<Choice>, Vec<Turn>),
    Loaded(Result<Vec<Turn>, String>),
    Prompt(Result<String, String>),
    Key(String, bool),
    Names(Vec<String>, Vec<String>),
    Noted(String),
    /// Text from elsewhere to be translated.
    Take(String),
    Translate(String),
    TranslateNow(u64),
    Translated(u64, Result<String, String>),
    Paste,
    Pasted(String),
    CopyTranslation,
    SearchTranslation,
    ChooseLanguage(Option<bool>),
    FilterLanguages(String),
    PickLanguage(usize),
    Found(u64, Result<Vec<Post>, String>),
    Preview(u64, usize, Option<Pixels>),
    NextPage(usize),
    PictureSource(usize, usize),
    PictureSave(usize, usize, bool),
    PictureSaved(u64, usize, bool),
}

/// One message with what is seen of it.
struct Line {
    turn: Turn,
    blocks: Rc<VecModel<ChatBlock>>,
    thoughts_open: bool,
    plain: bool,
    editing: bool,
}

impl Line {
    fn new(turn: Turn) -> Self {
        let line = Self {
            turn,
            blocks: Rc::default(),
            thoughts_open: false,
            plain: false,
            editing: false,
        };
        line.refresh(false);
        line
    }

    fn refresh(&self, fresh: bool) {
        let mut rows = blocks(&self.turn, self.thoughts_open);
        for (i, row) in rows.iter_mut().enumerate() {
            match self.blocks.row_data(i) {
                Some(old) => row.fresh = old.fresh,
                None => row.fresh = fresh,
            }
        }
        koon_m3::sync_model(&self.blocks, rows);
    }

    /// The first call that waits for the user.
    fn asks(&self, answered: &HashSet<String>) -> Option<&Call> {
        let mut calls = self.turn.calls.iter();
        calls
            .by_ref()
            .find(|call| !answered.contains(&call.id) && ai::needs_approval(call))
            .filter(|_| self.turn.role == Role::Model)
    }
}

/// The pieces of a message: Slint's styled text knows neither headings nor code
/// blocks nor tables.
fn blocks(turn: &Turn, thoughts_open: bool) -> Vec<ChatBlock> {
    let block = |kind, plain: &str, detail: &str| ChatBlock {
        kind,
        text: StyledText::default(),
        plain: plain.into(),
        detail: detail.into(),
        open: thoughts_open,
        fresh: false,
    };
    let mut blocks = Vec::new();
    if !turn.thinking.trim().is_empty() {
        blocks.push(block(BlockKind::Thought, turn.thinking.trim(), ""));
    }
    if turn.role == Role::Tool {
        let heading = turn.calls.first().map(ai::describe).unwrap_or_default();
        blocks.push(block(
            BlockKind::Code,
            &truncate(&turn.text, 2000),
            &heading,
        ));
        return blocks;
    }
    for (kind, text, detail) in split(&turn.text) {
        let mut block = block(kind, &text, &detail);
        if kind == BlockKind::Text {
            block.text = styled(&text);
        }
        blocks.push(block);
    }
    for (title, url) in &turn.sources {
        blocks.push(block(BlockKind::Source, title, url));
    }
    blocks
}

fn styled(text: &str) -> StyledText {
    StyledText::from_markdown(text)
        .or_else(|_| StyledText::from_markdown(&text.replace('<', "&lt;")))
        .unwrap_or_else(|_| StyledText::from_plain_text(text))
}

fn split(text: &str) -> Vec<(BlockKind, String, String)> {
    let mut blocks: Vec<(BlockKind, String, String)> = Vec::new();
    let mut words = String::new();
    let mut table = String::new();
    let mut code: Option<(String, String)> = None;
    fn end(blocks: &mut Vec<(BlockKind, String, String)>, text: &mut String, kind: BlockKind) {
        let said = std::mem::take(text);
        if !said.trim().is_empty() {
            blocks.push((kind, said.trim_matches('\n').into(), String::new()));
        }
    }
    for line in text.lines() {
        let trimmed = line.trim_start();
        if let Some((_, lines)) = &mut code {
            if trimmed.trim_end() == "```" {
                if let Some((language, lines)) = code.take() {
                    blocks.push((BlockKind::Code, lines.trim_end().into(), language));
                }
            } else {
                lines.push_str(line);
                lines.push('\n');
            }
            continue;
        }
        if !trimmed.starts_with('|') {
            end(&mut blocks, &mut table, BlockKind::Code);
        }
        let level = trimmed.chars().take_while(|c| *c == '#').count();
        if let Some(language) = trimmed.strip_prefix("```") {
            end(&mut blocks, &mut words, BlockKind::Text);
            code = Some((language.trim().to_owned(), String::new()));
        } else if (1..=6).contains(&level) && trimmed[level..].starts_with(' ') {
            end(&mut blocks, &mut words, BlockKind::Text);
            let heading = trimmed[level..].trim().replace("**", "");
            blocks.push((BlockKind::Heading, heading, level.to_string()));
        } else if trimmed.starts_with('|') {
            end(&mut blocks, &mut words, BlockKind::Text);
            table.push_str(trimmed);
            table.push('\n');
        } else if ["---", "***", "___"].contains(&trimmed.trim_end()) {
            end(&mut blocks, &mut words, BlockKind::Text);
        } else {
            words.push_str(line);
            words.push('\n');
        }
    }
    end(&mut blocks, &mut table, BlockKind::Code);
    end(&mut blocks, &mut words, BlockKind::Text);
    // Still being written.
    if let Some((language, lines)) = code {
        blocks.push((BlockKind::Code, lines.trim_end().into(), language));
    }
    blocks
}

struct Question {
    _job: Job,
    stop: Arc<AtomicBool>,
}

impl Drop for Question {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
struct Chat {
    lines: Vec<Line>,
    /// From before is there.
    loaded: bool,
    question: Option<Question>,
    choice: Choice,
    /// Instead of the one in the options.
    prompt: Option<String>,
    /// Model, tools and prompt of the conversation, and the prompt filled in.
    /// While they stay, the services get back what they sent.
    asked: Option<([String; 3], String)>,
    attached: Option<PathBuf>,
    tokens: Option<(u64, u64)>,
    /// The model whose key was looked for, and whether there is one.
    key: Option<(String, bool)>,
    saved: Vec<String>,
    prompts: Vec<String>,
    /// Calls that have an answer or are being run.
    answered: HashSet<String>,
    rounds: u8,
}

impl Chat {
    fn turns(&self) -> Vec<Turn> {
        self.lines.iter().map(|line| line.turn.clone()).collect()
    }

    fn say(&mut self, turn: Turn) {
        self.lines.push(Line::new(turn));
    }

    /// Something before the end is different now.
    fn changed(&mut self) {
        let mut turns = self.turns();
        ai::forget_origin(&mut turns);
        for (line, turn) in self.lines.iter_mut().zip(turns) {
            line.turn = turn;
        }
    }

    /// Of calls whose message is gone or that were never answered nothing can
    /// stay: services refuse half of a pair.
    fn tidy(&mut self) {
        let before = self.lines.len();
        let mut cut = false;
        let made: HashSet<String> = (self.lines.iter())
            .filter(|line| line.turn.role == Role::Model)
            .flat_map(|line| line.turn.calls.iter().map(|call| call.id.clone()))
            .collect();
        self.lines.retain(|line| {
            line.turn.role != Role::Tool || line.turn.calls.iter().all(|c| made.contains(&c.id))
        });
        let answers: HashSet<String> = (self.lines.iter())
            .filter(|line| line.turn.role == Role::Tool)
            .flat_map(|line| line.turn.calls.iter().map(|call| call.id.clone()))
            .collect();
        for line in &mut self.lines {
            if line.turn.role == Role::Model {
                let calls = line.turn.calls.len();
                line.turn.calls.retain(|call| answers.contains(&call.id));
                cut |= line.turn.calls.len() < calls;
            }
        }
        self.answered = answers;
        if cut || self.lines.len() < before {
            self.changed();
        }
    }

    fn busy(&self) -> bool {
        self.question.is_some()
    }
}

#[derive(Default)]
struct Translator {
    input: String,
    output: String,
    generation: u64,
    waiting: bool,
    /// Choosing the target (true) or the source.
    choosing: Option<bool>,
    filter: String,
}

struct Answer {
    id: u64,
    board: &'static Board,
    tags: Vec<String>,
    page: u32,
    posts: Vec<Post>,
    pictures: Vec<Image>,
    saved: HashSet<usize>,
    busy: HashSet<usize>,
    message: String,
    loading: bool,
    _job: Option<Job>,
}

#[derive(Default)]
struct Pictures {
    lookup: Option<Job>,
    answers: Vec<Answer>,
    count: u64,
    tags: Vec<String>,
}

#[derive(Default)]
pub struct Sidebar {
    pub popover: Popover,
    pub extended: bool,
    pub pinned: bool,
    page: usize,
    draft: String,
    suggested: usize,
    /// Of what is typed, for what comes later.
    typed: u64,
    /// To be written into the field.
    put: Cell<Option<String>>,
    chat: Chat,
    translator: Translator,
    boards: Pictures,
}

fn event(event: Event) -> Message {
    Message::View(super::Event::SidebarLeft(event))
}

/// The pages the options allow.
pub(crate) fn pages(options: &Options) -> Vec<LeftPage> {
    let mut pages = Vec::new();
    if options.number("policies.ai") != 0. {
        pages.push(LeftPage::Chat);
    }
    if options.enabled("sidebar.translator.enable") {
        pages.push(LeftPage::Translator);
    }
    if options.number("policies.weeb") == 1. {
        pages.push(LeftPage::Boards);
    }
    pages
}

fn copied(what: String) -> Task<Message> {
    quietly(async move {
        let done = blocking(move || launch::copy_to_clipboard(&what)).await;
        done.ok_or("panicked")?.map_err(|err| err.to_string())
    })
}

/// Opens a page in the browser. Nothing else: the address is from the web.
fn browse(url: &str) -> Task<Message> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Task::none();
    }
    let command = format!("xdg-open {}", launch::shell_quote(url));
    quietly(async move { launch::spawn_shell(&command, None).map_err(|err| err.to_string()) })
}

async fn clipboard() -> String {
    let paste = tokio::process::Command::new("wl-paste")
        .args(["--no-newline", "--type", "text"])
        .kill_on_drop(true)
        .output()
        .await;
    let paste = paste.map(|output| output.stdout).unwrap_or_default();
    truncate(&String::from_utf8_lossy(&paste), 20_000)
}

/// The picture on the clipboard, as a file.
async fn clipboard_picture() -> Option<PathBuf> {
    let run = |args: [&'static str; 2]| {
        let mut command = tokio::process::Command::new("wl-paste");
        command.args(args).kill_on_drop(true);
        async move { command.output().await.ok().map(|output| output.stdout) }
    };
    let kinds = run(["--list-types", "--no-newline"]).await?;
    if !String::from_utf8_lossy(&kinds).contains("image/png") {
        return None;
    }
    let picture = run(["--type", "image/png"]).await?;
    let folder = std::env::var_os("XDG_RUNTIME_DIR")?;
    let path = PathBuf::from(folder).join("koon-attached.png");
    tokio::fs::write(&path, picture).await.ok()?;
    Some(path)
}

fn home(path: &str) -> PathBuf {
    let path = path.trim().trim_matches(['"', '\'']);
    let path = path.strip_prefix("file://").unwrap_or(path);
    match (path.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => PathBuf::from(home).join(rest),
        _ => path.into(),
    }
}

fn icon(format: Format) -> &'static [u8] {
    match format {
        Format::OpenAi => symbolic::CHIP,
        _ => symbolic::SPARK,
    }
}

/// Does what the model wants.
fn run(call: Call, options: Options) -> Task<Message> {
    let again = call.clone();
    Task::perform(blocking(move || ai::run(&call, &options)), move |result| {
        event(Event::Did(
            again,
            result.unwrap_or("Error: panicked".into()),
        ))
    })
}

/// Those whose name or code has this in it.
fn languages(filter: &str) -> impl Iterator<Item = (&'static str, &'static str)> {
    let filter = filter.trim().to_lowercase();
    LANGUAGES.into_iter().filter(move |(code, name)| {
        name.to_lowercase().contains(&filter) || code.to_lowercase().starts_with(&filter)
    })
}

fn language(code: &str) -> &'static str {
    let known = LANGUAGES.iter().find(|(known, _)| *known == code);
    known.map_or("Auto", |(_, name)| name)
}

fn words() -> LeftWords {
    LeftWords {
        empty: text("Enjoy your empty sidebar…", "Boş kenar çubuğunun tadını çıkar…").into(),
        chat_heading: text("Large language models", "Büyük dil modelleri").into(),
        chat_hint: text(
            "Type /key to get started with online models\nCtrl+O to expand the sidebar\nCtrl+P to pin it",
            "Çevrimiçi modeller için /key yaz\nCtrl+O kenar çubuğunu genişletir\nCtrl+P sabitler",
        )
        .into(),
        chat_placeholder: text("Message the model… / for commands", "Modele yaz… komutlar için /").into(),
        boards_heading: text("Pictures", "Resimler").into(),
        boards_hint: text(
            "Enter tags to look for pictures\nA number at the end is the page\nType /mode to choose a board",
            "Resim aramak için etiket yaz\nSondaki sayı sayfadır\nPano seçmek için /mode yaz",
        )
        .into(),
        boards_placeholder: text("Enter tags, / for commands", "Etiket yaz, komutlar için /").into(),
        key_set: text("Key is set", "Anahtar var").into(),
        key_missing: text("No key", "Anahtar yok").into(),
        temperature: text("Temp.", "Sıc.").into(),
        tokens: text("tokens", "jeton").into(),
        send: text("Send", "Gönder").into(),
        stop: text("Stop", "Durdur").into(),
        attach: text("Attach a file", "Dosya ekle").into(),
        remove: text("Delete", "Sil").into(),
        copy: text("Copy", "Kopyala").into(),
        edit: text("Edit", "Düzenle").into(),
        save: text("Save", "Kaydet").into(),
        cancel: text("Cancel", "Vazgeç").into(),
        again: text("Ask again", "Yeniden sor").into(),
        source: text("View source", "Kaynağı göster").into(),
        allow: text("Allow", "İzin ver").into(),
        refuse: text("Refuse", "Reddet").into(),
        thought: text("Thought", "Düşünceler").into(),
        down: text("To the end", "En sona").into(),
        clear: text("Clear", "Temizle").into(),
        model: text("No model", "Model yok").into(),
        tool: text("Tools", "Araçlar").into(),
        translation: text("The translation comes here", "Çeviri burada görünür").into(),
        to_translate: text("Enter text to translate", "Çevrilecek metni yaz").into(),
        paste: text("Paste", "Yapıştır").into(),
        search: text("Search the web", "Web'de ara").into(),
        pick_language: text("Choose a language", "Dil seç").into(),
        find_language: text("Find a language", "Dil ara").into(),
        next_page: text("Next page", "Sonraki sayfa").into(),
        open_source: text("Open the source", "Kaynağı aç").into(),
        download: text("Download", "İndir").into(),
        wallpaper: text("Use as wallpaper", "Duvar kâğıdı yap").into(),
        expand: text("Expand (Ctrl+O)", "Genişlet (Ctrl+O)").into(),
        pin: text("Pin (Ctrl+P)", "Sabitle (Ctrl+P)").into(),
    }
}

pub fn window(dispatch: &Dispatch<Message>) -> Result<SidebarLeftWindow, PlatformError> {
    let ui = SidebarLeftWindow::new()?;
    let at = |i: i32| usize::try_from(i).unwrap_or(usize::MAX);
    connect!(ui, dispatch, {
        on_leave() => Message::View(super::Event::Close),
        on_pick_tab(i) => event(Event::Tab(at(i))),
        on_extend() => event(Event::Extend),
        on_pin() => event(Event::Pin),
        on_typed(text) => event(Event::Typed(text.into())),
        on_send(text) => event(Event::Send(text.into())),
        on_stop() => event(Event::Stop),
        on_attach() => event(Event::Attach),
        on_detach() => event(Event::Detach),
        on_clear() => event(Event::Clear),
        on_suggest(i) => event(Event::Suggest(at(i))),
        on_pick_suggestion(i) => event(Event::PickSuggestion(at(i))),
        on_copy_message(i) => event(Event::CopyMessage(at(i))),
        on_copy_block(i, block) => event(Event::CopyBlock(at(i), at(block))),
        on_ask_again(i) => event(Event::AskAgain(at(i))),
        on_remove_message(i) => event(Event::Remove(at(i))),
        on_edit_message(i, on) => event(Event::Edit(at(i), on)),
        on_save_message(i, text) => event(Event::SaveEdit(at(i), text.into())),
        on_source_of(i) => event(Event::Source(at(i))),
        on_toggle_thoughts(i) => event(Event::Thoughts(at(i))),
        on_open_link(address) => event(Event::Open(address.into())),
        on_decide(i, yes) => event(Event::Decide(at(i), yes)),
        on_translate(text) => event(Event::Translate(text.into())),
        on_paste() => event(Event::Paste),
        on_copy_translation() => event(Event::CopyTranslation),
        on_search_translation() => event(Event::SearchTranslation),
        on_choose_language(target) => event(Event::ChooseLanguage(Some(target))),
        on_cancel_language() => event(Event::ChooseLanguage(None)),
        on_filter_languages(text) => event(Event::FilterLanguages(text.into())),
        on_pick_language(i) => event(Event::PickLanguage(at(i))),
        on_next_page(i) => event(Event::NextPage(at(i))),
        on_picture_source(i, j) => event(Event::PictureSource(at(i), at(j))),
        on_picture_save(i, j) => event(Event::PictureSave(at(i), at(j), false)),
        on_picture_wallpaper(i, j) => event(Event::PictureSave(at(i), at(j), true)),
    });
    Ok(ui)
}

impl Sidebar {
    /// The surface may be there without being the view: it is pinned.
    pub fn is_open(&self) -> bool {
        self.popover.is_open()
    }

    pub fn width(&self) -> u32 {
        if self.extended { EXTENDED } else { SIDEBAR }
    }

    fn shown_page(&self, options: &Options) -> LeftPage {
        let pages = pages(options);
        let page = self.page.min(pages.len().saturating_sub(1));
        pages.get(page).copied().unwrap_or(LeftPage::None)
    }

    fn write(&mut self, text: impl Into<String>) {
        self.draft = text.into();
        self.suggested = 0;
        self.put.set(Some(self.draft.clone()));
    }

    /// The model that is asked: the chosen one, else the first that needs no
    /// key, else the first.
    fn model(&self, options: &Options) -> Option<Model> {
        let models = ai::models(options);
        let chosen = models.iter().find(|m| m.id == self.chat.choice.model);
        let free = || models.iter().find(|m| m.key.is_none());
        chosen.or_else(free).or(models.first()).cloned()
    }

    fn suggestions(&self, options: &Options) -> Vec<Suggestion> {
        let page = self.shown_page(options);
        let suggestion = |label: &str, insert: String, about: &str| Suggestion {
            label: label.into(),
            insert: insert.into(),
            about: about.into(),
        };
        let commands: &[(&str, &str, &str)] = match page {
            LeftPage::Chat => &COMMANDS,
            LeftPage::Boards => &BOARD_COMMANDS,
            _ => return Vec::new(),
        };
        let starts = |name: &str, typed: &str| name.to_lowercase().contains(&typed.to_lowercase());
        if !self.draft.starts_with('/') {
            let words = self.draft.rsplit_once(' ').map_or("", |(words, _)| words);
            let before = if words.is_empty() {
                String::new()
            } else {
                format!("{words} ")
            };
            let tags = self.boards.tags.iter().filter(|_| page == LeftPage::Boards);
            let tags = tags.map(|tag| suggestion(tag, format!("{before}{tag} "), ""));
            return tags.collect();
        }
        let Some((command, typed)) = self.draft.split_once(' ') else {
            let known = commands.iter().filter(|c| c.0.starts_with(&self.draft));
            let known =
                known.map(|(name, en, tr)| suggestion(name, format!("{name} "), text(en, tr)));
            return known.collect();
        };
        let insert = |value: &str| format!("{command} {value}");
        let named = |names: &[String]| -> Vec<Suggestion> {
            let names = names.iter().filter(|name| starts(name, typed));
            names
                .map(|name| suggestion(name, insert(name), ""))
                .collect()
        };
        match (page, command) {
            (LeftPage::Chat, "/model") => {
                let models = ai::models(options);
                let models = models
                    .iter()
                    .filter(|m| starts(&m.id, typed) || starts(&m.name, typed));
                models
                    .map(|m| suggestion(&m.name, insert(&m.id), &m.about))
                    .collect()
            }
            (LeftPage::Chat, "/tool") => {
                let tools = TOOLS.iter().filter(|(name, ..)| starts(name, typed));
                tools
                    .map(|(name, en, tr)| suggestion(name, insert(name), text(en, tr)))
                    .collect()
            }
            (LeftPage::Chat, "/prompt") => named(&self.chat.prompts),
            (LeftPage::Chat, "/save" | "/load") => named(&self.chat.saved),
            (LeftPage::Boards, "/mode") => {
                let boards = BOARDS
                    .iter()
                    .filter(|b| starts(b.id, typed) || starts(b.name, typed));
                let about = |board: &Board| text(board.about.0, board.about.1);
                boards
                    .map(|b| suggestion(b.name, insert(b.id), about(b)))
                    .collect()
            }
            _ => Vec::new(),
        }
    }
}

impl Panel {
    pub(super) fn open_sidebar_left(&mut self) -> Task<Message> {
        let side = &mut self.views.sidebar_left;
        side.popover.open();
        self.bar.ping = false;
        if side.chat.loaded || side.shown_page(&self.config.impulse) == LeftPage::None {
            return self.look_for_key();
        }
        side.chat.loaded = true;
        side.chat.choice = Choice::default();
        Task::batch([
            Task::perform(
                blocking(|| (Choice::load(), ai::load_chat(ai::LAST).unwrap_or_default())),
                |found| {
                    let (choice, turns) = found.unwrap_or_default();
                    event(Event::Started(Box::new(choice), turns))
                },
            ),
            Self::names(),
        ])
    }

    fn names() -> Task<Message> {
        let names = blocking(|| (ai::chat_names(), ai::prompt_names()));
        Task::perform(names, |names| {
            let (chats, prompts) = names.unwrap_or_default();
            event(Event::Names(chats, prompts))
        })
    }

    pub(super) fn close_sidebar_left(&mut self) -> Task<Message> {
        let side = &mut self.views.sidebar_left;
        side.translator.choosing = None;
        side.popover.close_far(self.look.pace, event(Event::Gone))
    }

    /// Whether the model has its key, which the pill at the top tells.
    fn look_for_key(&mut self) -> Task<Message> {
        let side = &self.views.sidebar_left;
        let Some(model) = side.model(&self.config.impulse) else {
            return Task::none();
        };
        let Some(id) = model.key else {
            return Task::done(event(Event::Key(model.id, true)));
        };
        Task::perform(blocking(move || ai::key(&id).is_some()), move |found| {
            event(Event::Key(model.id, found.unwrap_or(false)))
        })
    }

    fn note(&mut self, text: impl Into<String>) -> Task<Message> {
        self.views.sidebar_left.chat.say(Turn::note(text));
        Task::none()
    }

    fn save_last(&self) -> Task<Message> {
        let turns = self.views.sidebar_left.chat.turns();
        quietly(async move {
            let saved = blocking(move || ai::save_chat(ai::LAST, &turns)).await;
            saved.ok_or("panicked")?.map_err(|err| err.to_string())
        })
    }

    /// Asks the model to go on.
    fn ask(&mut self) -> Task<Message> {
        let options = &self.config.impulse;
        let chat = &self.views.sidebar_left.chat;
        let Some(model) = self.views.sidebar_left.model(options) else {
            let none = "No model on this computer is set up in ai.extraModels";
            return self.note(text(
                none,
                "ai.extraModels içinde bu bilgisayardaki bir model yok",
            ));
        };
        let prompt = chat
            .prompt
            .as_deref()
            .unwrap_or(options.text("ai.systemPrompt"));
        let tool = options.text("ai.tool").to_owned();
        let with = [model.id.clone(), tool.clone(), prompt.to_owned()];
        let window = self.windows.iter().find(|window| window.activated);
        let window = window.map_or("", |window| window.app_id.as_str());
        let filled = ai::fill_in(prompt, window);
        let chat = &mut self.views.sidebar_left.chat;
        let system = match &chat.asked {
            Some((before, system)) if *before == with => system.clone(),
            _ => {
                chat.changed();
                chat.asked = Some((with, filled.clone()));
                filled
            }
        };
        let turns = chat.turns();
        let temperature = chat.choice.temperature;
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let (send, heard) = futures::channel::mpsc::unbounded();
        let answer = Turn::by(&model.name);
        std::thread::spawn(move || {
            let answer =
                ai::request(&model, &turns, &system, temperature, &tool).and_then(|body| {
                    ai::ask(&model, &body, |part| {
                        let _ = send.unbounded_send(Event::Heard(vec![part]));
                        !stopped.load(Ordering::Relaxed)
                    })
                });
            let _ = send.unbounded_send(Event::Answered(Box::new(answer)));
        });
        // What comes close together is shown together.
        let heard = heard.ready_chunks(256).then(|events| async {
            tokio::time::sleep(PIECES).await;
            events
        });
        let heard = heard.flat_map(|events| {
            let mut parts = Vec::new();
            let mut end = None;
            for event in events {
                match event {
                    Event::Heard(more) => parts.extend(more),
                    other => end = Some(other),
                }
            }
            futures::stream::iter(std::iter::once(Event::Heard(parts)).chain(end))
        });
        let (task, job) = Task::job(heard, event);
        let chat = &mut self.views.sidebar_left.chat;
        chat.question = Some(Question { _job: job, stop });
        chat.say(answer);
        task
    }

    /// What was said is sent, or done if it is a command.
    fn say(&mut self, said: &str) -> Task<Message> {
        let said = said.trim();
        if said.is_empty() {
            return Task::none();
        }
        if said.starts_with('/') {
            let (command, value) = said.split_once(' ').unwrap_or((said, ""));
            return self.command(command, value.trim());
        }
        let side = &mut self.views.sidebar_left;
        if side.chat.busy() {
            return Task::none();
        }
        side.write("");
        side.chat.tidy();
        let file = side.chat.attached.take();
        side.chat.say(Turn::user(said, file));
        side.chat.rounds = 0;
        self.ask()
    }

    fn command(&mut self, command: &str, value: &str) -> Task<Message> {
        self.views.sidebar_left.write("");
        let options = &self.config.impulse;
        let chat = &mut self.views.sidebar_left.chat;
        match command {
            "/attach" => {
                if value.is_empty() {
                    return Task::done(event(Event::Attach));
                }
                let path = home(value);
                return Task::done(event(Event::Attached(Some(path))));
            }
            "/model" => {
                let models = ai::models(options);
                let Some(model) = models.iter().find(|m| m.id == value) else {
                    let names: Vec<_> = models.iter().map(|m| format!("- `{}`", m.id)).collect();
                    return self.note(format!(
                        "{}\n{}",
                        text("Models:", "Modeller:"),
                        names.join("\n")
                    ));
                };
                chat.choice.model.clone_from(&model.id);
                let choice = chat.choice.clone();
                let saved = quietly(async move {
                    let saved = blocking(move || choice.save()).await;
                    saved.ok_or("panicked")?.map_err(|err| err.to_string())
                });
                return Task::batch([saved, self.look_for_key()]);
            }
            "/tool" => {
                let Some((name, ..)) = TOOLS.iter().find(|(name, ..)| *name == value) else {
                    return self.note("/tool functions · search · none");
                };
                return self.save_option("ai.tool", (*name).into());
            }
            "/prompt" => {
                if value.is_empty() {
                    let now = chat
                        .prompt
                        .as_deref()
                        .unwrap_or(options.text("ai.systemPrompt"));
                    let now = format!("{}\n\n{now}", text("The prompt is:", "Yönerge:"));
                    return self.note(now);
                }
                let name = value.to_owned();
                let read = blocking(move || ai::prompt(&name).map_err(|e| format!("{name}: {e}")));
                return Task::perform(read, |read| {
                    event(Event::Prompt(read.unwrap_or(Err("panicked".into()))))
                });
            }
            "/key" => {
                let Some(model) = self.views.sidebar_left.model(options) else {
                    return Task::none();
                };
                let Some(id) = model.key else {
                    return self.note(text(
                        "This model needs no key",
                        "Bu model anahtar istemiyor",
                    ));
                };
                if value.is_empty() {
                    let how = text("Get a key and enter", "Bir anahtar al ve şunu yaz:");
                    return self.note(format!("{how} `/key …`\n\n[{0}]({0})", model.key_page));
                }
                // Never shown, and never part of the conversation.
                let key = value.to_owned();
                let stored = blocking(move || ai::store_key(&id, &key).map_err(|e| e.to_string()));
                return Task::perform(stored, move |stored| {
                    event(match stored.unwrap_or(Err("panicked".into())) {
                        Ok(()) => Event::Key(model.id, true),
                        Err(err) => Event::Noted(err),
                    })
                });
            }
            "/save" => {
                if value.is_empty() {
                    return self.note(text("Give it a name: /save NAME", "Bir ad ver: /save AD"));
                }
                let (name, turns) = (value.to_owned(), chat.turns());
                let saved = blocking(move || {
                    let saved = ai::save_chat(&name, &turns);
                    saved.map(|()| name).map_err(|err| err.to_string())
                });
                let saved = Task::perform(saved, |saved| {
                    let said = match saved.unwrap_or(Err("panicked".into())) {
                        Ok(name) => format!("{} {name}", text("Saved as", "Kaydedildi:")),
                        Err(err) => err,
                    };
                    event(Event::Noted(said))
                });
                return saved;
            }
            "/load" => {
                let name = value.to_owned();
                let turns =
                    blocking(move || ai::load_chat(&name).map_err(|e| format!("{name}: {e}")));
                return Task::perform(turns, |turns| {
                    event(Event::Loaded(turns.unwrap_or(Err("panicked".into()))))
                });
            }
            "/clear" => return Task::done(event(Event::Clear)),
            "/temp" => {
                let number = value.replace(',', ".").parse::<f64>();
                let Some(number) = number.ok().filter(|n| (0. ..=2.).contains(n)) else {
                    return self.note(text("A number from 0 to 2", "0 ile 2 arasında bir sayı"));
                };
                chat.choice.temperature = number;
                let choice = chat.choice.clone();
                return quietly(async move {
                    let saved = blocking(move || choice.save()).await;
                    saved.ok_or("panicked")?.map_err(|err| err.to_string())
                });
            }
            "/test" => {
                let mut turn = Turn::note(SAMPLE);
                turn.thinking = "Hm…".into();
                turn.sources
                    .push(("GitHub".into(), "https://github.com".into()));
                chat.say(turn);
            }
            _ => {
                let unknown = text("There is no command", "Böyle bir komut yok:");
                return self.note(format!("{unknown} `{command}`"));
            }
        }
        Task::none()
    }

    /// Does what the model may do by itself, and goes on once all is answered.
    fn go_on(&mut self) -> Task<Message> {
        let options = &self.config.impulse;
        let chat = &mut self.views.sidebar_left.chat;
        if chat.busy() {
            return Task::none();
        }
        let last = chat
            .lines
            .iter()
            .rposition(|line| line.turn.role == Role::Model);
        let Some(last) = last else {
            return Task::none();
        };
        let calls = chat.lines[last].turn.calls.clone();
        if calls.is_empty() && !chat.lines[last].turn.paused {
            return Task::none();
        }
        let mut tasks = Vec::new();
        for call in &calls {
            if ai::needs_approval(call) || !chat.answered.insert(call.id.clone()) {
                continue;
            }
            tasks.push(run(call.clone(), options.clone()));
        }
        let results = chat.lines[last + 1..].iter();
        let results = results.filter(|line| line.turn.role == Role::Tool).count();
        if results < calls.len() {
            return Task::batch(tasks);
        }
        chat.rounds += 1;
        if chat.rounds > ROUNDS {
            let long = "The model wanted to go on for too long";
            return self.note(text(long, "Model çok uzun süre devam etmek istedi"));
        }
        self.ask()
    }

    fn search(&mut self, words: &str) -> Task<Message> {
        let words = words.trim();
        let mut tags: Vec<String> = words.split_whitespace().map(str::to_owned).collect();
        match words.split_once(' ').map_or(words, |(command, _)| command) {
            "" => return Task::none(),
            "/clear" => {
                self.views.sidebar_left.write("");
                self.views.sidebar_left.boards.answers.clear();
                return Task::none();
            }
            "/mode" => {
                self.views.sidebar_left.write("");
                return match tags.get(1).and_then(|id| boards::board(id)) {
                    Some(board) => {
                        self.save_option("sidebar.booru.defaultProvider", board.id.into())
                    }
                    None => Task::none(),
                };
            }
            "+" | "/next" => {
                self.views.sidebar_left.write("");
                let last = self.views.sidebar_left.boards.answers.last();
                let Some((board, tags, page)) = last.map(|a| (a.board, a.tags.clone(), a.page))
                else {
                    return Task::none();
                };
                return self.find(board, tags, page + 1);
            }
            command if command.starts_with('/') => return Task::none(),
            _ => {}
        }
        // A number at the end is a page.
        let page = tags.last().and_then(|last| last.parse::<u32>().ok());
        if page.is_some() {
            tags.pop();
        }
        self.views.sidebar_left.write("");
        self.views.sidebar_left.boards.tags.clear();
        let id = self.config.impulse.text("sidebar.booru.defaultProvider");
        let board = boards::board(id).unwrap_or(&BOARDS[0]);
        self.find(board, tags, page.unwrap_or(1).max(1))
    }

    fn find(&mut self, board: &'static Board, tags: Vec<String>, page: u32) -> Task<Message> {
        let list = &mut self.views.sidebar_left.boards;
        list.count += 1;
        let id = list.count;
        let options = self.config.impulse.clone();
        let words = tags.clone();
        let found = blocking(move || boards::search(&options, board, &words, page));
        let found = futures::stream::once(found);
        let (task, job) = Task::job(found, move |found| {
            event(Event::Found(id, found.unwrap_or(Err("panicked".into()))))
        });
        if list.answers.len() == ANSWERS {
            list.answers.remove(0);
        }
        list.answers.push(Answer {
            id,
            board,
            tags,
            page,
            posts: Vec::new(),
            pictures: Vec::new(),
            saved: HashSet::new(),
            busy: HashSet::new(),
            message: String::new(),
            loading: true,
            _job: Some(job),
        });
        task
    }

    pub(super) fn update_sidebar_left(&mut self, message: Event) -> Task<Message> {
        let options = &self.config.impulse;
        let page = self.views.sidebar_left.shown_page(options);
        let side = &mut self.views.sidebar_left;
        match message {
            Event::Gone => {
                side.popover.gone();
            }
            Event::Tab(tab) => {
                side.page = tab.min(pages(options).len().saturating_sub(1));
                side.write("");
            }
            Event::Extend => side.extended = !side.extended,
            Event::Pin => side.pinned = !side.pinned,
            Event::Typed(text) => {
                side.draft = text;
                side.suggested = 0;
                side.typed += 1;
                let word = side.draft.rsplit(' ').next().unwrap_or_default().to_owned();
                if page != LeftPage::Boards || word.chars().count() < 2 || word.starts_with('/') {
                    side.boards.tags.clear();
                    return Task::none();
                }
                let (typed, options) = (side.typed, options.clone());
                let board = boards::board(options.text("sidebar.booru.defaultProvider"));
                let Some(board) = board else {
                    return Task::none();
                };
                // The one after the next letter replaces it.
                let tags = async move {
                    tokio::time::sleep(TAGS).await;
                    blocking(move || boards::suggest(&options, board, &word)).await
                };
                let (task, job) = Task::job(futures::stream::once(tags), move |tags| {
                    event(Event::Tags(typed, tags.unwrap_or_default()))
                });
                side.boards.lookup = Some(job);
                return task;
            }
            Event::Tags(typed, tags) => {
                if typed == side.typed {
                    side.boards.tags = tags;
                }
            }
            Event::Suggest(i) => side.suggested = i,
            Event::PickSuggestion(i) => {
                let suggestions = side.suggestions(options);
                let Some(picked) = suggestions.get(i) else {
                    return Task::none();
                };
                let insert = picked.insert.to_string();
                side.write(insert);
                side.boards.tags.clear();
            }
            Event::Send(said) => {
                return match page {
                    LeftPage::Chat => self.say(&said),
                    LeftPage::Boards => self.search(&said),
                    _ => Task::none(),
                };
            }
            Event::Stop => {
                side.chat.question = None;
                if let Some(line) = side.chat.lines.last_mut() {
                    line.turn.calls.clear();
                    if line.turn.text.is_empty() && line.turn.thinking.is_empty() {
                        side.chat.lines.pop();
                    }
                }
                return self.save_last();
            }
            Event::Attach => {
                return Task::perform(clipboard_picture(), |path| event(Event::Attached(path)));
            }
            Event::Attached(None) => side.write("/attach "),
            Event::Attached(Some(path)) => {
                if ai::file_kind(&path).is_some() {
                    side.chat.attached = Some(path);
                    side.write("");
                } else {
                    let only = text("Only pictures and PDFs:", "Yalnızca resim ve PDF:");
                    return self.note(format!("{only} {}", path.display()));
                }
            }
            Event::Detach => side.chat.attached = None,
            Event::Clear => {
                if page == LeftPage::Boards {
                    side.boards.answers.clear();
                    return Task::none();
                }
                if page != LeftPage::Chat {
                    return Task::none();
                }
                side.chat.question = None;
                side.chat.lines.clear();
                side.chat.answered.clear();
                side.chat.tokens = None;
                side.chat.asked = None;
                side.chat.attached = None;
                return self.save_last();
            }
            Event::CopyMessage(i) => {
                if let Some(line) = side.chat.lines.get(i) {
                    return copied(line.turn.text.clone());
                }
            }
            Event::CopyBlock(i, block) => {
                let line = side.chat.lines.get(i);
                if let Some(block) = line.and_then(|line| line.blocks.row_data(block)) {
                    return copied(block.plain.into());
                }
            }
            Event::AskAgain(i) => {
                if side.chat.busy() || i >= side.chat.lines.len() {
                    return Task::none();
                }
                side.chat.lines.truncate(i);
                // The answers to the calls of the message go with it.
                side.chat.tidy();
                side.chat.rounds = 0;
                return self.ask();
            }
            Event::Remove(i) => {
                if side.chat.busy() || i >= side.chat.lines.len() {
                    return Task::none();
                }
                let note = side.chat.lines.remove(i).turn.role == Role::Note;
                if !note {
                    side.chat.tidy();
                    side.chat.changed();
                }
                return self.save_last();
            }
            Event::Edit(i, on) => {
                for (at, line) in side.chat.lines.iter_mut().enumerate() {
                    line.editing = on && at == i;
                }
            }
            Event::SaveEdit(i, text) => {
                let busy = side.chat.busy();
                if let Some(line) = side.chat.lines.get_mut(i) {
                    line.editing = false;
                    if busy || line.turn.text == text {
                        return Task::none();
                    }
                    line.turn.text = text;
                    line.refresh(false);
                    side.chat.changed();
                    return self.save_last();
                }
            }
            Event::Source(i) => {
                if let Some(line) = side.chat.lines.get_mut(i) {
                    line.plain = !line.plain;
                }
            }
            Event::Thoughts(i) => {
                if let Some(line) = side.chat.lines.get_mut(i) {
                    line.thoughts_open = !line.thoughts_open;
                    line.refresh(false);
                }
            }
            Event::Open(address) => return browse(&address),
            Event::Decide(i, yes) => {
                let chat = &mut side.chat;
                let Some(line) = chat.lines.get(i) else {
                    return Task::none();
                };
                let Some(call) = line.asks(&chat.answered).cloned() else {
                    return Task::none();
                };
                chat.answered.insert(call.id.clone());
                if yes {
                    return run(call, options.clone());
                }
                return Task::done(event(Event::Did(call, "The user refused this.".into())));
            }
            Event::Did(call, result) => {
                if !side.chat.answered.contains(&call.id) {
                    // The conversation is another one now.
                    return Task::none();
                }
                side.chat.say(Turn::answer(call, result));
                return self.go_on();
            }
            Event::Heard(parts) => {
                let fresh = options.enabled("sidebar.ai.textFadeIn");
                if side.chat.busy()
                    && let Some(line) = side.chat.lines.last_mut()
                {
                    for part in parts {
                        if let Part::Usage(read, written) = part {
                            side.chat.tokens = Some((read, written));
                        } else {
                            line.turn.take(part);
                        }
                    }
                    line.refresh(fresh);
                }
            }
            Event::Answered(answer) => {
                if !side.is_open() {
                    self.bar.ping = true;
                }
                if side.chat.question.take().is_none() {
                    return Task::none();
                }
                match *answer {
                    Ok(turn) => {
                        if let Some(line) = side.chat.lines.last_mut() {
                            line.turn = turn;
                            line.refresh(false);
                        }
                    }
                    Err(err) => {
                        if let Some(line) = side.chat.lines.last_mut() {
                            line.turn.calls.clear();
                            if line.turn.text.is_empty() && line.turn.thinking.is_empty() {
                                side.chat.lines.pop();
                            }
                        }
                        side.chat.say(Turn::note(err));
                    }
                }
                return Task::batch([self.save_last(), self.go_on()]);
            }
            Event::Started(choice, turns) => {
                side.chat.choice = *choice;
                if side.chat.lines.is_empty() {
                    side.chat.lines = turns.into_iter().map(Line::new).collect();
                    side.chat.tidy();
                }
                return self.look_for_key();
            }
            Event::Loaded(turns) => match turns {
                Ok(turns) => {
                    side.chat.question = None;
                    side.chat.lines = turns.into_iter().map(Line::new).collect();
                    side.chat.tidy();
                    return self.save_last();
                }
                Err(err) => return self.note(err),
            },
            Event::Prompt(prompt) => match prompt {
                Ok(prompt) => {
                    side.chat.prompt = Some(prompt.trim().to_owned());
                    return self.note(text("The prompt is in use", "Yönerge kullanılıyor"));
                }
                Err(err) => return self.note(err),
            },
            Event::Key(model, found) => side.chat.key = Some((model, found)),
            Event::Names(saved, prompts) => (side.chat.saved, side.chat.prompts) = (saved, prompts),
            Event::Noted(said) => {
                side.chat.say(Turn::note(said));
                return Self::names();
            }

            Event::Take(text) => {
                let translator = pages(options)
                    .iter()
                    .position(|p| *p == LeftPage::Translator);
                let Some(translator) = translator else {
                    return Task::none();
                };
                side.page = translator;
                side.put.set(Some(text.clone()));
                let open = if side.is_open() {
                    Task::none()
                } else {
                    self.update_view(super::Event::Toggle(View::SidebarLeft))
                };
                return Task::batch([open, Task::done(event(Event::Translate(text)))]);
            }
            Event::Translate(text) => {
                let translator = &mut side.translator;
                translator.generation += 1;
                translator.input = text;
                translator.waiting = false;
                if translator.input.trim().is_empty() {
                    translator.output.clear();
                    return Task::none();
                }
                let delay = options
                    .number("sidebar.translator.delay")
                    .clamp(100., 5000.);
                let now = event(Event::TranslateNow(translator.generation));
                return Task::after(Duration::from_millis(delay as u64), now);
            }
            Event::TranslateNow(generation) => {
                let translator = &mut side.translator;
                if generation != translator.generation {
                    return Task::none();
                }
                translator.waiting = true;
                let (options, input) = (options.clone(), translator.input.clone());
                let translated = blocking(move || services::translate(&options, &input));
                return Task::perform(translated, move |translated| {
                    let translated = translated.unwrap_or(Err("panicked".into()));
                    event(Event::Translated(generation, translated))
                });
            }
            Event::Translated(generation, translated) => {
                let translator = &mut side.translator;
                if generation == translator.generation {
                    translator.waiting = false;
                    translator.output = translated.unwrap_or_else(|err| err);
                }
            }
            Event::Paste => return Task::perform(clipboard(), |text| event(Event::Pasted(text))),
            Event::Pasted(text) => {
                side.put.set(Some(text.clone()));
                return Task::done(event(Event::Translate(text)));
            }
            Event::CopyTranslation => return copied(side.translator.output.clone()),
            Event::SearchTranslation => {
                let base = options.text("search.engineBaseUrl");
                let words = services::encode(&side.translator.output);
                return browse(&format!("{base}{words}"));
            }
            Event::ChooseLanguage(target) => {
                side.translator.choosing = target;
                side.translator.filter.clear();
            }
            Event::FilterLanguages(filter) => side.translator.filter = filter,
            Event::PickLanguage(i) => {
                let Some(target) = side.translator.choosing.take() else {
                    return Task::none();
                };
                let Some((code, _)) = languages(&side.translator.filter).nth(i) else {
                    return Task::none();
                };
                let key = if target {
                    "language.translator.targetLanguage"
                } else {
                    "language.translator.sourceLanguage"
                };
                let again = event(Event::Translate(side.translator.input.clone()));
                return Task::batch([self.save_option(key, code.into()), Task::done(again)]);
            }

            Event::Found(id, found) => {
                let width = side.width() as f32 - AROUND;
                let Some(answer) = side.boards.answers.iter_mut().find(|a| a.id == id) else {
                    return Task::none();
                };
                answer.loading = false;
                match found {
                    Ok(posts) => answer.posts = posts,
                    Err(err) => answer.message = err,
                }
                if answer.posts.is_empty() {
                    if answer.message.is_empty() {
                        answer.message = text("Nothing found", "Hiçbir şey bulunamadı").into();
                    }
                    return Task::none();
                }
                answer.pictures = vec![Image::default(); answer.posts.len()];
                let (places, _) = boards::rows(&answer.posts, width, GAP, LOWEST);
                let work = answer.posts.clone().into_iter().zip(places).enumerate();
                let options = options.clone();
                let previews = futures::stream::iter(work).map(move |(i, (post, place))| {
                    let options = options.clone();
                    let [w, h] = [place[2], place[3]].map(|side| (side * SCALE) as u32);
                    let preview = blocking(move || {
                        let picture = boards::preview(&options, &post).ok()?;
                        let radius = ROUND * SCALE;
                        Some(pictures::rounded(&picture, w.max(1), h.max(1), radius))
                    });
                    async move { (i, preview.await.flatten()) }
                });
                let (task, job) = Task::job(previews.buffer_unordered(4), move |(i, preview)| {
                    event(Event::Preview(id, i, preview))
                });
                answer._job = Some(job);
                return task;
            }
            Event::Preview(id, i, preview) => {
                let answer = side.boards.answers.iter_mut().find(|a| a.id == id);
                let slot = answer.and_then(|answer| answer.pictures.get_mut(i));
                if let (Some(slot), Some(preview)) = (slot, preview) {
                    *slot = pictures::image(preview);
                }
            }
            Event::NextPage(i) => {
                if let Some(answer) = side.boards.answers.get(i) {
                    let (board, tags, page) = (answer.board, answer.tags.clone(), answer.page);
                    return self.find(board, tags, page + 1);
                }
            }
            Event::PictureSource(i, j) => {
                let answer = side.boards.answers.get(i);
                if let Some(post) = answer.and_then(|answer| answer.posts.get(j)) {
                    return browse(&post.source);
                }
            }
            Event::PictureSave(i, j, wallpaper) => {
                let Some(answer) = side.boards.answers.get_mut(i) else {
                    return Task::none();
                };
                let Some(post) = answer.posts.get(j).cloned() else {
                    return Task::none();
                };
                if !answer.busy.insert(j) {
                    return Task::none();
                }
                let (id, options) = (answer.id, options.clone());
                let saved = blocking(move || {
                    let path = boards::download(&options, &post)?;
                    if wallpaper {
                        let path = launch::shell_quote(&path.to_string_lossy());
                        let set = format!("koon-wall --set {path}");
                        launch::spawn_shell(&set, None).map_err(|err| err.to_string())?;
                    }
                    Ok::<_, String>(())
                });
                return Task::perform(saved, move |saved| {
                    let saved = saved.unwrap_or(Err("panicked".into()));
                    if let Err(err) = &saved {
                        log::warn!("the picture was not saved: {err}");
                    }
                    event(Event::PictureSaved(id, j, saved.is_ok()))
                });
            }
            Event::PictureSaved(id, j, saved) => {
                if let Some(answer) = side.boards.answers.iter_mut().find(|a| a.id == id) {
                    answer.busy.remove(&j);
                    if saved {
                        answer.saved.insert(j);
                    }
                }
            }
        }
        Task::none()
    }
}

impl Panel {
    pub fn sync_sidebar_left(&self, ui: &SidebarLeftWindow) {
        apply_look(ui, &self.look);
        let options = &self.config.impulse;
        let side = &self.views.sidebar_left;
        ui.set_words(words());
        ui.set_open(side.popover.is_open());
        ui.set_extended(side.extended);
        ui.set_pinned(side.pinned);
        let pages = pages(options);
        let page = side.shown_page(options);
        let tabs = pages.iter().map(|page| {
            let (name, icon) = match page {
                LeftPage::Chat => (text("Intelligence", "Yapay zekâ"), symbolic::SPARK),
                LeftPage::Translator => (text("Translator", "Çevirici"), symbolic::TRANSLATE),
                _ => (text("Anime", "Anime"), symbolic::IMAGE),
            };
            LeftTab {
                page: *page,
                name: name.into(),
                icon: glyph(icon),
            }
        });
        ui.set_tabs(refreshed(ui.get_tabs(), tabs.collect()));
        ui.set_tab(side.page.min(pages.len().saturating_sub(1)) as i32);
        let suggestions = side.suggestions(options);
        ui.set_suggested(side.suggested.min(suggestions.len().saturating_sub(1)) as i32);
        ui.set_suggestions(refreshed(ui.get_suggestions(), suggestions));
        match page {
            LeftPage::Chat => self.sync_chat(ui),
            LeftPage::Translator => self.sync_translator(ui),
            LeftPage::Boards => self.sync_boards(ui),
            LeftPage::None => {}
        }
        if let Some(text) = side.put.take() {
            ui.invoke_put(text.into());
        }
    }

    fn sync_chat(&self, ui: &SidebarLeftWindow) {
        let options = &self.config.impulse;
        let side = &self.views.sidebar_left;
        let chat = &side.chat;
        let models = ai::models(options);
        let last = chat.lines.len().saturating_sub(1);
        let lines = chat.lines.iter().enumerate().map(|(i, line)| {
            let turn = &line.turn;
            let (name, picture) = match turn.role {
                Role::User => (text("You", "Sen").into(), symbolic::USER),
                Role::Model => {
                    let format = models.iter().find(|m| m.name == turn.model);
                    let format = format.map_or(Format::OpenAi, |model| model.format);
                    (turn.model.as_str().into(), icon(format))
                }
                Role::Tool => (text("Result", "Sonuç").into(), symbolic::CODE),
                Role::Note => (text("Shell", "Kabuk").into(), symbolic::INFO),
            };
            let file = turn.file.as_ref().and_then(|file| file.file_name());
            ChatLine {
                user: turn.role == Role::User,
                // The answer to a call goes with the call.
                note: matches!(turn.role, Role::Note | Role::Tool),
                name,
                icon: glyph(picture),
                blocks: line.blocks.clone().into(),
                busy: chat.busy() && i == last,
                editing: line.editing,
                plain: line.plain,
                asks: (line.asks(&chat.answered).filter(|_| !chat.busy()))
                    .map(|call| format!("{}\n{}", call.name, ai::describe(call)))
                    .unwrap_or_default()
                    .into(),
                attached: file
                    .map_or_else(String::new, |f| f.to_string_lossy().into())
                    .into(),
            }
        });
        ui.set_chat(refreshed(ui.get_chat(), lines.collect()));
        let edited = chat.lines.iter().find(|line| line.editing);
        ui.set_edited_text(edited.map_or("", |line| line.turn.text.as_str()).into());
        let model = side.model(options);
        ui.set_has_key(match (&model, &chat.key) {
            (Some(model), Some((id, found))) if *id == model.id => *found,
            _ => true,
        });
        // The newer models of Claude decide that themselves.
        let warm = model.as_ref().is_some_and(|m| m.format != Format::Claude);
        let warmth = if warm {
            format!("{:.1}", chat.choice.temperature)
        } else {
            String::new()
        };
        ui.set_temperature(warmth.into());
        ui.set_model(model.map_or_else(SharedString::default, |model| model.name.into()));
        ui.set_tool(options.text("ai.tool").into());
        let tokens = chat
            .tokens
            .map(|(read, written)| (read + written).to_string());
        ui.set_tokens(tokens.unwrap_or_default().into());
        ui.set_asking(chat.busy());
        let file = chat.attached.as_ref().and_then(|file| file.file_name());
        ui.set_attached(
            file.map_or_else(String::new, |f| f.to_string_lossy().into())
                .into(),
        );
    }

    fn sync_translator(&self, ui: &SidebarLeftWindow) {
        let options = &self.config.impulse;
        let translator = &self.views.sidebar_left.translator;
        ui.set_translated(translator.output.as_str().into());
        ui.set_translating(translator.waiting);
        let from = language(options.text("language.translator.sourceLanguage"));
        let to = language(options.text("language.translator.targetLanguage"));
        ui.set_from(from.into());
        ui.set_to(to.into());
        ui.set_picks_language(translator.choosing.is_some());
        ui.set_language(
            if translator.choosing == Some(true) {
                to
            } else {
                from
            }
            .into(),
        );
        let names: Vec<SharedString> = if translator.choosing.is_some() {
            languages(&translator.filter)
                .map(|(_, name)| name.into())
                .collect()
        } else {
            Vec::new()
        };
        ui.set_languages(refreshed(ui.get_languages(), names));
    }

    fn sync_boards(&self, ui: &SidebarLeftWindow) {
        let side = &self.views.sidebar_left;
        let id = self.config.impulse.text("sidebar.booru.defaultProvider");
        ui.set_board(boards::board(id).unwrap_or(&BOARDS[0]).name.into());
        ui.set_asking(false);
        ui.set_attached(SharedString::default());
        let width = side.width() as f32 - AROUND;
        let old = ui.get_answers();
        let rows = side.boards.answers.iter().enumerate().map(|(i, answer)| {
            let old = old.row_data(i).unwrap_or_default();
            let (places, height) = boards::rows(&answer.posts, width, GAP, LOWEST);
            let pictures =
                places
                    .iter()
                    .enumerate()
                    .map(|(j, [x, y, width, height])| BoardPicture {
                        x: *x,
                        y: *y,
                        width: *width,
                        height: *height,
                        picture: answer.pictures.get(j).cloned().unwrap_or_default(),
                        tags: truncate(&answer.posts[j].tags, 200).into(),
                        saved: answer.saved.contains(&j),
                        busy: answer.busy.contains(&j),
                    });
            let tags = answer.tags.iter().map(SharedString::from).collect();
            BoardAnswer {
                board: answer.board.name.into(),
                page: format!("{} {}", text("Page", "Sayfa"), answer.page).into(),
                tags: refreshed(old.tags, tags),
                message: answer.message.as_str().into(),
                pictures: refreshed(old.pictures, pictures.collect()),
                height,
                more: !answer.posts.is_empty(),
                busy: answer.loading,
            }
        });
        let rows: Vec<BoardAnswer> = rows.collect();
        ui.set_answers(refreshed(old, rows));
    }
}

#[cfg(test)]
mod tests {
    use koon_m3::App;
    use koon_m3::testing::Ui;
    use koon_theme::testing::settle;
    use serde_json::json;

    use super::*;

    struct Shown(Panel);

    impl App for Shown {
        type Message = Message;
        type Window = SidebarLeftWindow;
        fn update(&mut self, message: Message) -> Task<Message> {
            self.0.update(message)
        }
        fn sync(&self, ui: &SidebarLeftWindow) {
            self.0.sync_sidebar_left(ui);
        }
    }

    fn open(options: &[(&str, serde_json::Value)]) -> Ui<Shown> {
        let mut panel = crate::tests::panel();
        for (key, value) in options {
            panel.config.impulse = panel.config.impulse.with(key, value.clone());
        }
        let _ = panel.update_view(super::super::Event::Toggle(View::SidebarLeft));
        Ui::new(Shown(panel), |_, dispatch| window(&dispatch))
    }

    fn answer(text: &str, calls: Vec<Call>) -> Turn {
        let mut turn = Turn::by("Claude Opus 5.6");
        turn.text = text.into();
        turn.thinking = "The user says hello.".into();
        turn.calls = calls;
        turn
    }

    fn call(name: &str, input: serde_json::Value) -> Call {
        Call {
            id: "c1".into(),
            name: name.into(),
            input,
        }
    }

    fn side(ui: &mut Ui<Shown>) -> &mut Sidebar {
        &mut ui.app.0.views.sidebar_left
    }

    fn shot(ui: &Ui<Shown>, name: &str, width: f32) {
        settle();
        ui.shot(name, width, 900.);
    }

    #[test]
    fn the_options_decide_which_pages_there_are() {
        let ui = open(&[("policies.ai", json!(0)), ("policies.weeb", json!(2))]);
        shot(&ui, "sidebar-left-empty", 460.);
        assert!(ui.shows("Enjoy your empty sidebar…"));
        let ui = open(&[("sidebar.translator.enable", json!(true))]);
        shot(&ui, "sidebar-left-chat-start", 460.);
        for tab in ["Intelligence", "Translator", "Anime"] {
            assert!(ui.can_click(tab), "{tab}");
        }
    }

    #[test]
    fn a_message_comes_in_pieces() {
        let pieces =
            split("Hi\n\n# Head\ntext\n```rust\nfn x() {}\n\n1\n```\n|a|\n|-|\nend\n```\nopen");
        let kinds: Vec<BlockKind> = pieces.iter().map(|piece| piece.0).collect();
        use BlockKind::{Code, Heading, Text};
        assert_eq!(kinds, [Text, Heading, Text, Code, Code, Text, Code]);
        assert_eq!(pieces[3].1, "fn x() {}\n\n1");
        assert_eq!(pieces[3].2, "rust");
        // What the styled text does not know is shown as it is.
        let _ = styled("a <b>tag</b> and $x$ [broken](");
    }

    #[test]
    fn a_command_runs_only_when_it_is_allowed() {
        let mut ui = open(&[]);
        let wants = call("run_shell_command", json!({"command": "uname -r"}));
        side(&mut ui)
            .chat
            .say(Turn::user("Which kernel is this?", None));
        side(&mut ui).chat.say(Turn::default());
        side(&mut ui).chat.question = Some(Question {
            _job: Task::<Message>::job(futures::stream::empty::<()>(), |()| Message::Finished).1,
            stop: Arc::default(),
        });
        let turn = answer("Let me **look**.", vec![wants]);
        ui.send(event(Event::Answered(Box::new(Ok(turn)))));
        shot(&ui, "sidebar-left-asks", 460.);
        assert!(ui.can_click("Allow"));
        assert!(side(&mut ui).chat.answered.is_empty());
        ui.click("Refuse");
        assert!(side(&mut ui).chat.answered.contains("c1"));
        assert!(!ui.can_click("Allow"));
    }

    #[test]
    fn half_a_pair_does_not_stay() {
        let mut chat = Chat::default();
        chat.say(Turn::user("Hi", None));
        chat.say(answer("", vec![call("get_shell_config", json!({}))]));
        chat.tidy();
        assert!(chat.lines[1].turn.calls.is_empty());
        chat.say(Turn::answer(
            call("get_shell_config", json!({})),
            "{}".into(),
        ));
        chat.tidy();
        assert_eq!(chat.lines.len(), 2);
    }

    #[test]
    fn a_conversation_looks_right() {
        let mut ui = open(&[]);
        let chat = &mut side(&mut ui).chat;
        chat.say(Turn::user("Show me how messages look", None));
        let mut turn = answer(SAMPLE, Vec::new());
        turn.sources
            .push(("Kōon OS".into(), "https://github.com".into()));
        chat.say(turn);
        chat.tokens = Some((1200, 345));
        ui.sync();
        shot(&ui, "sidebar-left-chat", 460.);
        ui.send(event(Event::Thoughts(1)));
        ui.send(event(Event::Extend));
        ui.send(event(Event::Edit(0, true)));
        shot(&ui, "sidebar-left-chat-wide", 750.);
        ui.send(event(Event::SaveEdit(0, "Other".into())));
        assert_eq!(side(&mut ui).chat.lines[0].turn.text, "Other");
        ui.send(event(Event::Remove(1)));
        assert_eq!(side(&mut ui).chat.lines.len(), 1);
    }

    #[test]
    fn commands_are_suggested_and_a_key_is_never_shown() {
        let mut ui = open(&[]);
        ui.send(event(Event::Typed("/mo".into())));
        shot(&ui, "sidebar-left-commands", 460.);
        assert!(ui.can_click("/model"));
        ui.send(event(Event::PickSuggestion(0)));
        assert_eq!(side(&mut ui).draft, "/model ");
        shot(&ui, "sidebar-left-models", 460.);
        assert!(ui.can_click("Claude Opus 5.6"));
        ui.send(event(Event::Send("/model gemini-2.5-flash".into())));
        assert_eq!(side(&mut ui).chat.choice.model, "gemini-2.5-flash");
        let _ = ui.app.0.command("/key", "secret");
        assert!(side(&mut ui).chat.lines.is_empty());
        ui.send(event(Event::Send("/temp 9".into())));
        assert_eq!(side(&mut ui).chat.choice.temperature, 0.5);
    }

    #[test]
    fn translator_translates_the_last_text() {
        let mut ui = open(&[
            ("policies.ai", json!(0)),
            ("sidebar.translator.enable", json!(true)),
        ]);
        ui.send(event(Event::Translate("Merhaba".into())));
        ui.send(event(Event::Translate("Merhaba dünya".into())));
        ui.send(event(Event::Translated(1, Ok("old".into()))));
        assert_eq!(side(&mut ui).translator.output, "");
        ui.send(event(Event::Translated(2, Ok("Hello world".into()))));
        assert_eq!(side(&mut ui).translator.output, "Hello world");
        shot(&ui, "sidebar-left-translator", 460.);
        ui.send(event(Event::ChooseLanguage(Some(true))));
        ui.send(event(Event::FilterLanguages("türk".into())));
        assert!(ui.can_click("Türkçe"));
        shot(&ui, "sidebar-left-language", 460.);
    }

    #[test]
    fn a_board_fills_its_rows() {
        let mut ui = open(&[("policies.ai", json!(0))]);
        ui.send(event(Event::Send("sky clouds 2".into())));
        let answer = &side(&mut ui).boards.answers[0];
        assert_eq!((answer.page, answer.tags.len()), (2, 2));
        let post = |width, height| Post::sample(width, height);
        let posts = vec![
            post(1600., 900.),
            post(900., 1200.),
            post(1000., 1000.),
            post(1920., 1080.),
        ];
        ui.send(event(Event::Found(1, Ok(posts))));
        for (i, tone) in [90, 140, 190].into_iter().enumerate() {
            let bytes = [tone, 120, 200, 255].repeat(400 * 300);
            let picture = pictures::from_rgba(400, 300, bytes).unwrap();
            let picture = pictures::rounded(&picture, 400, 300, 18.);
            ui.send(event(Event::Preview(1, i, Some(picture))));
        }
        shot(&ui, "sidebar-left-boards", 460.);
        ui.send(event(Event::Send("/clear".into())));
        assert!(side(&mut ui).boards.answers.is_empty());
        ui.send(event(Event::Send("/mode danbooru".into())));
        assert_eq!(
            ui.app
                .0
                .config
                .impulse
                .text("sidebar.booru.defaultProvider"),
            "danbooru"
        );
    }

    #[test]
    fn pinned_it_stays_when_something_else_opens() {
        let mut ui = open(&[]);
        ui.send(event(Event::Pin));
        ui.send(Message::View(super::super::Event::Toggle(View::Session)));
        assert!(side(&mut ui).is_open());
        ui.send(Message::View(super::super::Event::Toggle(
            View::SidebarLeft,
        )));
        assert!(!side(&mut ui).is_open());
    }
}
