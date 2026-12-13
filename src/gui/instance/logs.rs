use std::ops::Range;
use std::path::PathBuf;
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext as _, ClipboardItem, Context, Entity, FocusHandle, HighlightStyle, Hsla,
    InteractiveElement as _, IntoElement, KeyBinding, ListHorizontalSizingBehavior,
    ParentElement as _, Render, ScrollHandle, ScrollStrategy, SharedString,
    StatefulInteractiveElement as _, Styled as _, StyledText, Subscription,
    UniformListScrollHandle, Window, actions, div, px, uniform_list,
};
use gpui_base::input::{InputEvent, InputState};
use rust_i18n::t;

use crate::gui::common::runtime;
use crate::gui::common::state::AppState;
use crate::gui::common::time;
use crate::gui::shell::app;
use moonglass::theme::{ActiveTheme as _, Elevation, Palette};
use moonglass::{Button, IconName, TextField, h_flex, icon, scrollbar, scrollbars, v_flex};
use riven_launch::instances::logs::{LogFile, LogKind};

actions!(logs, [FindInLog, CloseFind]);

const KEY_CONTEXT: &str = "Logs";
const FIND_CONTEXT: &str = "LogFind";
const FIND_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-f"
} else {
    "ctrl-f"
};
const COUNT_WIDTH: f32 = 84.;
const FIND_HINT: &str = if cfg!(target_os = "macos") {
    "⌘F"
} else {
    "Ctrl+F"
};

/// Binds the Logs tab's shortcuts.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(FIND_KEY, FindInLog, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", CloseFind, Some(FIND_CONTEXT)),
    ]);
}

const ROW_HEIGHT: f32 = 20.;
const LIST_WIDTH: f32 = 230.;
/// Room on the file list's right for its scrollbar.
const GUTTER: f32 = 14.;
/// How often the logs and crash-reports folders are listed again.
const RESCAN: Duration = Duration::from_secs(2);

/// What the log pane shows.
#[derive(Clone, PartialEq, Eq)]
enum Source {
    /// This launcher session's game output, else `latest.log`.
    Current,
    File(PathBuf),
}

/// The Logs tab: the running game's output, older logs and crash reports.
pub struct LogsView {
    id: String,
    game_dir: PathBuf,
    scroll: UniformListScrollHandle,
    list_scroll: ScrollHandle,
    source: Source,
    files: Vec<LogFile>,
    /// Lines of the file shown, or of `latest.log` when no launch from this session has output.
    file: Option<Vec<(bool, SharedString)>>,
    shown: usize,
    uploading: bool,
    /// The last paste of what is shown.
    pasted: Option<String>,
    /// Why the game crashed, when a crash report is shown and tells.
    diagnosis: Option<riven_launch::instances::crash::Diagnosis>,
    focus: FocusHandle,
    find: Find,
    _state: Subscription,
    _find: Subscription,
}

/// The find bar and what it found in the lines shown.
struct Find {
    input: Entity<InputState>,
    open: bool,
    /// The query, lowercased.
    query: String,
    /// Numbers of the lines that hold the query, counted from the session's first line.
    hits: Vec<usize>,
    /// Lines up to this number are searched.
    scanned: usize,
    /// Whether the hits are of this session's output rather than a file.
    live: bool,
    /// The hit the arrows move from, by line number.
    current: Option<usize>,
    /// The query changed: pick a hit near the view and scroll to it.
    jump: bool,
}

/// Longest part of a line drawn; text past it is laid out and painted every frame for nothing.
const SHOWN_CHARS: usize = 1000;

/// A log line as drawn: cut short when it is very long. Copying still takes the whole line.
pub fn display_line(text: &SharedString) -> SharedString {
    match text.char_indices().nth(SHOWN_CHARS) {
        Some((end, _)) => format!("{}…", &text[..end]).into(),
        None => text.clone(),
    }
}

/// Where `query`, already lowercased, occurs in `line` regardless of case.
fn occurrences(line: &str, query: &str) -> Vec<Range<usize>> {
    if query.is_empty() {
        return Vec::new();
    }
    // An ASCII byte never sits inside a multibyte character, so bytes can be compared as they are.
    if query.is_ascii() {
        let (hay, needle) = (line.as_bytes(), query.as_bytes());
        let mut found = Vec::new();
        let mut at = 0;
        while at + needle.len() <= hay.len() {
            if hay[at..at + needle.len()].eq_ignore_ascii_case(needle) {
                found.push(at..at + needle.len());
                at += needle.len();
            } else {
                at += 1;
            }
        }
        return found;
    }
    // Lowercasing can change a character's length, so map the folded bytes back to the line's.
    let mut folded = String::with_capacity(line.len());
    let mut origin = Vec::with_capacity(line.len());
    for (at, ch) in line.char_indices() {
        for lower in ch.to_lowercase() {
            folded.push(lower);
            origin.extend(std::iter::repeat_n(at, lower.len_utf8()));
        }
    }
    folded
        .match_indices(query)
        .map(|(start, hit)| {
            let last = origin[start + hit.len() - 1];
            origin[start]..last + line[last..].chars().next().map_or(0, char::len_utf8)
        })
        .collect()
}

/// How many characters of a line are drawn, the width it takes in the mono font.
fn shown_chars(line: &str) -> usize {
    if line.is_ascii() {
        line.len().min(SHOWN_CHARS + 1)
    } else {
        line.chars().take(SHOWN_CHARS + 1).count()
    }
}

pub fn color(stderr: bool, line: &str, c: &Palette) -> Hsla {
    if stderr || line.contains("/ERROR]") || line.contains("/FATAL]") {
        c.warn
    } else if line.contains("/WARN]") {
        c.warn.opacity(0.75)
    } else if line.contains("/DEBUG]") {
        c.muted
    } else {
        c.text2
    }
}

impl LogsView {
    pub fn new(id: String, game_dir: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state = AppState::global(cx);
        let _state = cx.observe(&state, |_, _, cx| cx.notify());
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("logs.find_placeholder").to_string())
        });
        let _find = cx.subscribe(&input, |this, input, event, cx| match event {
            InputEvent::Change => {
                this.find.query = input.read(cx).value().to_lowercase();
                this.find.current = None;
                this.find.jump = true;
                this.reset_hits();
                cx.notify();
            }
            InputEvent::PressEnter { shift, .. } => this.step(!*shift, cx),
            _ => {}
        });
        let mut view = Self {
            id,
            game_dir,
            scroll: UniformListScrollHandle::new(),
            list_scroll: ScrollHandle::new(),
            source: Source::Current,
            files: Vec::new(),
            file: None,
            shown: 0,
            uploading: false,
            pasted: None,
            diagnosis: None,
            focus: cx.focus_handle(),
            find: Find {
                input,
                open: false,
                query: String::new(),
                hits: Vec::new(),
                scanned: 0,
                live: false,
                current: None,
                jump: false,
            },
            _state,
            _find,
        };
        view.read_file(true, cx);
        view.rescan(cx);
        view
    }

    /// Picks up new logs and crash reports, and rereads the shown file when it changes.
    fn rescan(&mut self, cx: &mut Context<Self>) {
        let dir = self.game_dir.clone();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(RESCAN).await;
                let dir = dir.clone();
                let files = runtime::blocking(move || riven_launch::instances::logs::list(&dir))
                    .await
                    .unwrap_or_default();
                let alive = this.update(cx, |this, cx| {
                    if files == this.files {
                        return;
                    }
                    let path = this.path();
                    let stamp = |files: &[LogFile]| {
                        files.iter().find(|f| f.path == path).map(|f| f.modified)
                    };
                    let changed = stamp(&files) != stamp(&this.files);
                    this.files = files;
                    if changed {
                        this.read_file(false, cx);
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    fn path(&self) -> PathBuf {
        match &self.source {
            Source::Current => self.game_dir.join("logs").join("latest.log"),
            Source::File(path) => path.clone(),
        }
    }

    fn is_crash(&self) -> bool {
        matches!(&self.source, Source::File(path)
            if self.files.iter().any(|f| f.path == *path && f.kind == LogKind::Crash))
    }

    /// Lists the logs folder and reads what is selected again; `fresh` scrolls as on first open.
    fn read_file(&mut self, fresh: bool, cx: &mut Context<Self>) {
        let path = self.path();
        let dir = self.game_dir.clone();
        cx.spawn(async move |this, cx| {
            let (files, lines, diagnosis) = runtime::blocking(move || {
                let lines = riven_launch::instances::logs::read(&path)
                    .map(|text| {
                        text.lines()
                            .map(|l| (false, SharedString::from(riven_launch::strip_ansi(l))))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                let files = riven_launch::instances::logs::list(&dir);
                (files, lines, super::crash::explain(dir, path))
            })
            .await
            .unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                this.files = files;
                this.file = Some(lines);
                this.reset_hits();
                this.diagnosis = diagnosis;
                if fresh {
                    this.shown = 0;
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn select(&mut self, source: Source, cx: &mut Context<Self>) {
        if self.source != source {
            self.source = source;
            self.file = None;
            self.reset_hits();
            self.pasted = None;
            self.diagnosis = None;
            self.read_file(true, cx);
        }
    }

    fn lines<'a>(&'a self, cx: &'a App) -> LogLines<'a> {
        match (
            &self.source,
            AppState::global(cx).read(cx).sessions.get(&self.id),
        ) {
            (Source::Current, Some(s)) if !s.log.is_empty() => LogLines::Session(&s.log, s.dropped),
            _ => LogLines::File(self.file.as_deref().unwrap_or_default()),
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
    }

    fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.open = true;
        self.find.input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        cx.notify();
    }

    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.open = false;
        self.find
            .input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.find.query.clear();
        self.find.current = None;
        self.reset_hits();
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// Searches the lines shown again from the start.
    fn reset_hits(&mut self) {
        self.find.hits.clear();
        self.find.scanned = 0;
    }

    /// Searches the lines added since the last frame, and from the start when the lines were replaced.
    fn update_hits(&mut self, cx: &App) {
        let lines = self.lines(cx);
        let (first, end, live) = (lines.first(), lines.first() + lines.len(), lines.is_live());
        let reset = live != self.find.live || end < self.find.scanned;
        let from = if reset {
            first
        } else {
            self.find.scanned.max(first)
        };
        let query = &self.find.query;
        let found: Vec<usize> = if query.is_empty() {
            Vec::new()
        } else {
            (from..end)
                .filter(|&n| {
                    lines
                        .get(n - first)
                        .is_some_and(|(_, l)| !occurrences(l, query).is_empty())
                })
                .collect()
        };
        let scrolled = -f32::from(self.scroll.0.borrow().base_handle.offset().y);
        let top = first + (scrolled / ROW_HEIGHT) as usize;
        let find = &mut self.find;
        if reset {
            find.hits.clear();
        }
        find.live = live;
        find.scanned = end;
        find.hits.drain(..find.hits.partition_point(|&n| n < first));
        find.hits.extend(found);
        if find
            .current
            .is_some_and(|n| find.hits.binary_search(&n).is_ok())
        {
            return;
        }
        find.current = find
            .hits
            .iter()
            .find(|&&n| n >= top)
            .or(find.hits.last())
            .copied();
        if find.jump && find.current.is_some() {
            find.jump = false;
            self.reveal(first);
        }
    }

    /// Moves to the next hit, or the previous one.
    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let hits = &self.find.hits;
        if hits.is_empty() {
            return;
        }
        let at = self.find.current.and_then(|n| hits.binary_search(&n).ok());
        let next = match (at, forward) {
            (Some(i), true) => (i + 1) % hits.len(),
            (Some(i), false) => (i + hits.len() - 1) % hits.len(),
            (None, true) => 0,
            (None, false) => hits.len() - 1,
        };
        self.find.current = Some(hits[next]);
        let first = self.lines(cx).first();
        self.reveal(first);
        cx.notify();
    }

    fn reveal(&self, first: usize) {
        if let Some(n) = self.find.current {
            self.scroll
                .scroll_to_item(n.saturating_sub(first), ScrollStrategy::Center);
        }
    }

    fn upload(&mut self, cx: &mut Context<Self>) {
        if self.uploading {
            return;
        }
        let text = self.lines(cx).join();
        self.uploading = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let posted =
                runtime::spawn(async move { riven_launch::instances::logs::upload(&text).await })
                    .await
                    .unwrap_or_else(|_| Err(riven_launch::LaunchError::Upload("cancelled".into())));
            let _ = this.update(cx, |this, cx| {
                this.uploading = false;
                match posted {
                    Ok(url) => {
                        cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                        moonglass::toast::show(
                            moonglass::toast::ToastKind::Success,
                            t!("logs.uploaded", url = url).to_string(),
                            cx,
                        );
                        this.pasted = Some(url);
                    }
                    Err(e) => moonglass::toast::show(
                        moonglass::toast::ToastKind::Error,
                        e.to_string(),
                        cx,
                    ),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn render_find(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let c = cx.theme().colors;
        let hits = self.find.hits.len();
        let count = if self.find.query.is_empty() {
            None
        } else if hits == 0 {
            Some(t!("logs.find_none").to_string())
        } else {
            let at = self
                .find
                .current
                .and_then(|n| self.find.hits.binary_search(&n).ok())
                .map_or(0, |i| i + 1);
            Some(format!("{at}/{hits}"))
        };
        h_flex()
            .key_context(FIND_CONTEXT)
            .on_action(cx.listener(|this, _: &CloseFind, window, cx| this.close_find(window, cx)))
            .absolute()
            .occlude()
            .top(px(8.))
            .right(px(GUTTER + 8.))
            .gap(px(4.))
            .p(px(6.))
            .rounded(px(10.))
            .border_1()
            .border_color(c.border)
            .bg(c.panel)
            .shadow(cx.theme().shadow(Elevation::Popover))
            .child(
                TextField::new(&self.find.input)
                    .leading(IconName::Search)
                    .w(px(280.)),
            )
            .child(
                div()
                    .w(px(COUNT_WIDTH))
                    .flex_none()
                    .whitespace_nowrap()
                    .text_center()
                    .font_family(cx.theme().mono.clone())
                    .text_size(px(11.))
                    .text_color(if hits == 0 { c.warn } else { c.muted })
                    .children(count),
            )
            .child(
                Button::new("find-prev")
                    .ghost()
                    .icon(IconName::ChevronUp)
                    .tooltip(t!("logs.find_prev"))
                    .disabled(hits == 0)
                    .on_click(cx.listener(|this, _, _, cx| this.step(false, cx))),
            )
            .child(
                Button::new("find-next")
                    .ghost()
                    .icon(IconName::ChevronDown)
                    .tooltip(t!("logs.find_next"))
                    .disabled(hits == 0)
                    .on_click(cx.listener(|this, _, _, cx| this.step(true, cx))),
            )
            .child(
                Button::new("find-close")
                    .ghost()
                    .icon(IconName::Close)
                    .tooltip(t!("logs.find_close"))
                    .on_click(cx.listener(|this, _, window, cx| this.close_find(window, cx))),
            )
    }

    fn render_list(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let c = cx.theme().colors;
        let row = |id: SharedString,
                   label: String,
                   detail: Option<String>,
                   on: bool,
                   tint: Option<Hsla>,
                   source: Source,
                   cx: &mut Context<Self>| {
            v_flex()
                .id(id)
                .px(px(8.))
                .py(px(5.))
                .rounded(px(6.))
                .cursor_pointer()
                .map(|r| {
                    if on {
                        r.bg(c.sel)
                    } else {
                        r.hover(|s| s.bg(c.row))
                    }
                })
                .on_click(cx.listener(move |this, _, _, cx| this.select(source.clone(), cx)))
                .child(
                    div()
                        .truncate()
                        .text_color(tint.unwrap_or(if on { c.text } else { c.text2 }))
                        .child(label),
                )
                .children(detail.map(|d| div().text_size(px(11.)).text_color(c.muted).child(d)))
        };
        let mut items = vec![
            row(
                "log-current".into(),
                t!("logs.current").to_string(),
                None,
                self.source == Source::Current,
                None,
                Source::Current,
                cx,
            )
            .into_any_element(),
        ];
        for (kind, caption) in [
            (LogKind::Crash, t!("logs.crashes")),
            (LogKind::Log, t!("logs.files")),
        ] {
            let files: Vec<&LogFile> = self.files.iter().filter(|f| f.kind == kind).collect();
            if files.is_empty() {
                continue;
            }
            items.push(
                moonglass::caption(caption, cx)
                    .mt(px(10.))
                    .into_any_element(),
            );
            for (i, f) in files.into_iter().enumerate() {
                let source = Source::File(f.path.clone());
                let on = self.source == source;
                let tint = (kind == LogKind::Crash).then_some(c.warn);
                items.push(
                    row(
                        SharedString::from(format!("log-{kind:?}-{i}")),
                        f.name.clone(),
                        Some(time::ago(f.modified)),
                        on,
                        tint,
                        source,
                        cx,
                    )
                    .into_any_element(),
                );
            }
        }
        div()
            .relative()
            .w(px(LIST_WIDTH))
            .flex_none()
            .h_full()
            .border_r_1()
            .border_color(c.border)
            .child(
                v_flex()
                    .id("log-files")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.list_scroll)
                    .py(px(8.))
                    .pl(px(8.))
                    .pr(px(GUTTER))
                    .gap(px(1.))
                    .text_size(px(12.))
                    .children(items),
            )
            .child(scrollbar(&self.list_scroll))
    }
}

enum LogLines<'a> {
    Session(&'a std::collections::VecDeque<(bool, SharedString)>, usize),
    File(&'a [(bool, SharedString)]),
}

impl LogLines<'_> {
    fn len(&self) -> usize {
        match self {
            Self::Session(l, _) => l.len(),
            Self::File(l) => l.len(),
        }
    }

    fn get(&self, ix: usize) -> Option<&(bool, SharedString)> {
        match self {
            Self::Session(l, _) => l.get(ix),
            Self::File(l) => l.get(ix),
        }
    }

    /// The number of the first line, counted from the start of the output.
    fn first(&self) -> usize {
        match self {
            Self::Session(_, dropped) => *dropped,
            Self::File(_) => 0,
        }
    }

    fn is_live(&self) -> bool {
        matches!(self, Self::Session(..))
    }

    fn join(&self) -> String {
        (0..self.len())
            .filter_map(|i| self.get(i))
            .map(|(_, l)| l.as_ref())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

impl Render for LogsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let c = theme.colors;
        let mono = theme.mono.clone();
        let (len, live) = {
            let lines = self.lines(cx);
            (lines.len(), lines.is_live())
        };
        self.update_hits(cx);
        if len != self.shown {
            let fresh = self.shown == 0;
            let following = fresh || self.scroll.is_scrolled_to_end().unwrap_or(true);
            self.shown = len;
            if fresh && !live && self.is_crash() {
                self.scroll.scroll_to_item(0, ScrollStrategy::Top);
            } else if following && len > 0 {
                self.scroll.scroll_to_item(len - 1, ScrollStrategy::Bottom);
            }
        }
        let dir = self.game_dir.join("logs");
        let source: SharedString = match (&self.source, live) {
            (_, true) => t!("logs.session").into(),
            (Source::Current, false) => t!("logs.latest").into(),
            (Source::File(path), false) => path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
                .into(),
        };
        let toolbar = h_flex()
            .flex_none()
            .flex_wrap()
            .gap(px(10.))
            .px(px(18.))
            .py(px(10.))
            .border_b_1()
            .border_color(c.row)
            .child(
                h_flex()
                    .flex_1()
                    .min_w(px(200.))
                    .gap(px(8.))
                    .text_color(c.muted)
                    .child(icon(IconName::Terminal, c.muted).flex_none())
                    .child(div().min_w_0().truncate().child(source.to_string()))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_family(mono)
                            .text_size(px(11.))
                            .child(t!("logs.lines", n = len).to_string()),
                    ),
            )
            .child(
                h_flex()
                    .ml_auto()
                    .gap(px(10.))
                    .child(
                        Button::new("find-log")
                            .ghost()
                            .icon(IconName::Search)
                            .tooltip(t!("logs.find", key = FIND_HINT))
                            .disabled(len == 0)
                            .on_click(cx.listener(|this, _, window, cx| {
                                if this.find.open {
                                    this.close_find(window, cx)
                                } else {
                                    this.open_find(window, cx)
                                }
                            })),
                    )
                    .when(!live, |row| {
                        row.child(
                            Button::new("reload-log")
                                .ghost()
                                .icon(IconName::Refresh)
                                .tooltip(t!("logs.reload"))
                                .on_click(cx.listener(|this, _, _, cx| this.read_file(true, cx))),
                        )
                    })
                    .when_some(self.pasted.clone(), |row, url| {
                        row.child(
                            Button::new("open-paste")
                                .ghost()
                                .icon(IconName::ExternalLink)
                                .tooltip(url.clone())
                                .on_click(move |_, _, cx| cx.open_url(&url)),
                        )
                    })
                    .child(
                        Button::new("upload-log")
                            .icon(IconName::Upload)
                            .label(if self.uploading {
                                t!("logs.uploading")
                            } else {
                                t!("logs.upload")
                            })
                            .tooltip(t!("logs.upload_hint"))
                            .disabled(len == 0 || self.uploading)
                            .on_click(cx.listener(|this, _, _, cx| this.upload(cx))),
                    )
                    .child(
                        moonglass::copy_button(
                            "copy-log",
                            {
                                let view = cx.entity().downgrade();
                                move |cx| {
                                    view.read_with(cx, |this, cx| this.lines(cx).join())
                                        .unwrap_or_default()
                                }
                            },
                            cx,
                        )
                        .label(t!("logs.copy"))
                        .disabled(len == 0),
                    )
                    .child(
                        Button::new("open-logs")
                            .ghost()
                            .icon(IconName::Folder)
                            .tooltip(t!("instance.open_folder"))
                            .on_click(move |_, _, cx| cx.open_with_system(&dir)),
                    ),
            );
        let widest = {
            let lines = self.lines(cx);
            (0..len).max_by_key(|&i| lines.get(i).map_or(0, |(_, l)| shown_chars(l)))
        };
        let body = if len == 0 {
            app::placeholder(
                IconName::Terminal,
                t!("logs.empty_title").into(),
                t!("logs.empty_hint").into(),
                cx,
            )
            .into_any_element()
        } else {
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .child(
                    uniform_list(
                        "log",
                        len,
                        cx.processor(move |this, range: Range<usize>, _, cx| {
                            let c = cx.theme().colors;
                            let mono = cx.theme().mono.clone();
                            let lines = this.lines(cx);
                            let first = lines.first();
                            let query = &this.find.query;
                            range
                                .filter_map(|ix| {
                                    let (stderr, text) = lines.get(ix)?;
                                    let shown = display_line(text);
                                    let current = this.find.current == Some(first + ix);
                                    let mark = HighlightStyle {
                                        background_color: Some(c.accent.opacity(if current {
                                            0.6
                                        } else {
                                            0.3
                                        })),
                                        ..HighlightStyle::default()
                                    };
                                    let marks: Vec<_> = occurrences(&shown, query)
                                        .into_iter()
                                        .map(|r| (r, mark))
                                        .collect();
                                    Some(
                                        div()
                                            .h(px(ROW_HEIGHT))
                                            .px(px(18.))
                                            .font_family(mono.clone())
                                            .text_size(px(12.))
                                            .line_height(px(ROW_HEIGHT))
                                            .whitespace_nowrap()
                                            .text_color(color(*stderr, text, &c))
                                            .when(current, |row| row.bg(c.row))
                                            .child(StyledText::new(shown).with_highlights(marks)),
                                    )
                                })
                                .collect::<Vec<_>>()
                        }),
                    )
                    .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
                    .with_width_from_item(widest)
                    .size_full()
                    .py(px(6.))
                    .track_scroll(&self.scroll),
                )
                .child(scrollbars(&self.scroll))
                .into_any_element()
        };
        let find_bar = self.find.open.then(|| self.render_find(cx));
        h_flex()
            .id("logs")
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &FindInLog, window, cx| this.open_find(window, cx)))
            .size_full()
            .items_start()
            .child(self.render_list(cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(toolbar)
                    .children(
                        self.diagnosis
                            .as_ref()
                            .filter(|_| !live)
                            .map(|d| super::crash::banner(&self.id, d, cx)),
                    )
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .child(body)
                            .children(find_bar),
                    ),
            )
    }
}

pub fn view(id: String, game_dir: PathBuf, window: &mut Window, cx: &mut App) -> Entity<LogsView> {
    cx.new(|cx| LogsView::new(id, game_dir, window, cx))
}

#[cfg(test)]
mod tests {
    use super::occurrences;

    #[test]
    fn occurrences_are_byte_ranges_of_the_original_line() {
        let line = "[Render thread/WARN]: Ошибка İstanbul ОШИБКА";
        let found: Vec<&str> = occurrences(line, "ошибка")
            .into_iter()
            .map(|r| &line[r])
            .collect();
        assert_eq!(found, ["Ошибка", "ОШИБКА"]);
        let found: Vec<&str> = occurrences(line, "stanbul ош")
            .into_iter()
            .map(|r| &line[r])
            .collect();
        assert_eq!(found, ["stanbul ОШ"]);
        assert_eq!(occurrences("[main/warn] WARN", "warn").len(), 2);
    }
}
