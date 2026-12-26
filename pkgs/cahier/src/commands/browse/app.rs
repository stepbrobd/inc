//! What the browser shows and what each key does to it, without the terminal

use std::cmp::Reverse;
use std::collections::HashSet;
use std::mem::{replace, take};
use std::ops::Range;
use std::path::{Path, PathBuf};

use clap::Parser;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::widgets::ListState;
use tantivy::Term;
use tantivy::tokenizer::TextAnalyzer;

use super::page::Page;
use crate::commands::list::Filter;
use crate::config::{Config, SearchCfg};
use crate::entry::Entry;
use crate::graph::{Graph, Link};
use crate::search::SearchIndex;
use crate::search::query::{FindQuery, Found, StatusFilter};
use crate::snapshot::Snapshot;

/// Text of a hit, which only its line is taken from
const SNIPPET_CHARS: usize = 40;

/// Entries a page key moves in a list
const PAGE: usize = 10;

/// The search line, with the filters of `find`
#[derive(Parser)]
#[command(no_binary_name = true, disable_help_flag = true)]
struct SearchLine {
    words: Vec<String>,
    #[arg(short, long)]
    project: Option<String>,
    #[arg(long)]
    kind: Option<String>,
    #[arg(long = "tag")]
    tags: Vec<String>,
    #[arg(long)]
    status: Option<String>,
}

/// What a key asks of the terminal
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Act {
    Stay,
    Quit,
    /// The path of an entry and a line in it
    Edit(String, usize),
}

/// A screen above the results
pub(super) enum View {
    Page(Page),
    Walk(Walk),
    Help,
}

/// An entry with its neighbors in the graph of links
pub(super) struct Walk {
    pub center: Page,
    /// The centers before this one
    pub trail: Vec<Page>,
    /// What links to the center, and what it links to
    pub neighbors: [Vec<Neighbor>; 2],
    pub states: [ListState; 2],
    /// The column the keys move in
    pub focus: usize,
}

pub(super) struct Neighbor {
    pub entry: Entry,
    /// Whether it links to the center and the center to it
    pub both: bool,
}

impl Walk {
    // finds the neighbors of a new center, with the keys on the entry at `from` when it is one of them
    fn look_around(&mut self, wiki: &Wiki, from: Option<&str>) {
        self.neighbors = wiki.neighbors(&self.center.path);
        self.states = self
            .neighbors
            .each_ref()
            .map(|column| ListState::default().with_selected((!column.is_empty()).then_some(0)));
        if self.neighbors[self.focus].is_empty() {
            self.focus = 1 - self.focus;
        }
        for (side, column) in self.neighbors.iter().enumerate() {
            let place = column
                .iter()
                .position(|n| Some(n.entry.path.as_str()) == from);
            if place.is_some() {
                self.focus = side;
                self.states[side].select(place);
            }
        }
    }
}

/// An entry of the results, with the line of the match
pub(super) struct Hit {
    pub entry: Entry,
    line: Option<usize>,
}

/// The entries as of the last read
struct Wiki {
    index: SearchIndex,
    graph: Graph,
    warning: Option<String>,
}

impl Wiki {
    fn read(root: &Path, cfg: &Config, cache: &Path) -> anyhow::Result<Wiki> {
        let opened = SearchIndex::open_in(cache, root, cfg)?;
        Ok(Wiki {
            index: opened.index,
            graph: Graph::read(&Snapshot::from_worktree(root, cfg)?, cfg)?,
            warning: opened.warnings.into_iter().next(),
        })
    }

    // the neighbors of the entry at `path`, its own project first, then by project and the newest first
    fn neighbors(&self, path: &str) -> [Vec<Neighbor>; 2] {
        let Graph { entries, to, from } = &self.graph;
        let Some(center) = self.graph.find(path) else {
            return Default::default();
        };
        let sides = [&from[center], &to[center]];
        [0, 1].map(|side| {
            let neighbor = |link: &Link| Neighbor {
                entry: entries[link.entry].clone(),
                both: sides[1 - side].iter().any(|back| back.entry == link.entry),
            };
            let mut column: Vec<Neighbor> = sides[side].iter().map(neighbor).collect();
            column.sort_by_cached_key(|Neighbor { entry, .. }| {
                let project = entry.project.clone();
                let other = project != entries[center].project;
                (other, project, Reverse(entry.updated.clone()))
            });
            column
        })
    }
}

pub(super) struct App<'a> {
    pub root: &'a Path,
    cfg: &'a Config,
    /// The directory of the search index
    cache: PathBuf,
    search: SearchCfg,
    wiki: Wiki,
    pub line: String,
    pub hits: Vec<Hit>,
    pub list: ListState,
    pub marks: Marks,
    /// The selected entry
    pub preview: Option<Page>,
    /// The last one is on the screen, the results when there is none
    pub views: Vec<View>,
    pub note: Option<String>,
    /// Whether the preview was on the screen in the last frame
    pub wide: bool,
    /// Whether `line` changed since the last search
    changed: bool,
}

impl<'a> App<'a> {
    pub(super) fn new(root: &'a Path, cfg: &'a Config, cache: PathBuf) -> anyhow::Result<App<'a>> {
        let wiki = Wiki::read(root, cfg, &cache)?;
        let mut app = App {
            root,
            cfg,
            cache,
            search: SearchCfg {
                entries_per_page: usize::MAX,
                sections_per_entry: 1,
                snippet_chars: SNIPPET_CHARS,
                ..cfg.search.clone()
            },
            marks: Marks::new(&wiki.index)?,
            wiki,
            line: String::new(),
            hits: Vec::new(),
            list: ListState::default(),
            preview: None,
            views: Vec::new(),
            note: None,
            wide: false,
            changed: true,
        };
        app.settle()?;
        app.note = app.wiki.warning.take().or(app.note);
        Ok(app)
    }

    /// Reads the wiki again, keeping the place in it
    pub(super) fn reload(&mut self) -> anyhow::Result<()> {
        self.wiki = Wiki::read(self.root, self.cfg, &self.cache)?;
        let selected = self.preview.as_ref().map(|page| page.path.clone());
        self.changed = true;
        self.settle()?;
        let mut hits = self.hits.iter();
        if let Some(at) = hits.position(|hit| selected.as_ref() == Some(&hit.entry.path)) {
            self.select(at)?;
        }
        self.note = self.wiki.warning.take().or(self.note.take());
        match self.views.pop() {
            Some(View::Page(page)) => self.open(&page.path, Some(page.line()))?,
            Some(View::Walk(walk)) => self.walk_to(&walk.center.path, walk.trail)?,
            view => self.views.extend(view),
        }
        Ok(())
    }

    /// Searches when the line changed since the last search
    pub(super) fn settle(&mut self) -> anyhow::Result<()> {
        if take(&mut self.changed) {
            self.search()?;
        }
        Ok(())
    }

    // a line that is no query leaves the results as they are, with a note
    fn search(&mut self) -> anyhow::Result<()> {
        let line = match SearchLine::try_parse_from(self.line.split_whitespace()) {
            Ok(line) => line,
            Err(err) => {
                let text = err.to_string();
                let first = text.lines().next().unwrap_or_default();
                self.note = Some(first.trim_start_matches("error: ").to_owned());
                return Ok(());
            }
        };
        let tags: Vec<String> = line.tags.iter().map(|tag| tag.to_lowercase()).collect();
        let text = line.words.join(" ");
        let query = FindQuery {
            // the filters are checked along with the words, of which there has to be one
            text: if text.is_empty() { "any" } else { &text }.to_owned(),
            project: line.project.clone(),
            kind: line.kind.clone(),
            tags: tags.clone(),
            status: match line.status.as_deref() {
                None => StatusFilter::Default,
                Some("any") => StatusFilter::Any,
                Some(status) => StatusFilter::Only(status.to_owned()),
            },
            ..FindQuery::default()
        };
        self.note = self.wiki.index.problem(&query, &self.cfg.schema)?;
        if self.note.is_some() {
            return Ok(());
        }
        let hit = |entry: &Entry, line| Hit {
            entry: entry.clone(),
            line,
        };
        self.marks.terms.clear();
        if text.is_empty() {
            let filter = Filter {
                project: line.project.as_deref(),
                kind: line.kind.as_deref(),
                tags: &tags,
                status: line.status.as_deref().or(Some("any")),
                since: None,
            };
            let entries = self.wiki.graph.entries.iter();
            let entries = entries.filter(|entry| filter.matches(entry));
            self.hits = entries.map(|entry| hit(entry, None)).collect();
            self.hits
                .sort_by(|a, b| b.entry.updated.cmp(&a.entry.updated));
        } else {
            let found = self.wiki.index.find(&query, &self.search)?;
            self.marks.look_for(&self.wiki.index, &text, &found)?;
            self.note = remark(&found);
            // an entry written between the reads of the index and of the snapshot is not in both
            let graph = &self.wiki.graph;
            let known = found.hits.iter().filter_map(|found| {
                let line = found.sections.first().map(|section| section.line as usize);
                Some(hit(&graph.entries[graph.find(&found.path)?], line))
            });
            self.hits = known.collect();
        }
        self.list = ListState::default();
        self.select(0)
    }

    // selects the result at `place`, if there is one
    fn select(&mut self, place: usize) -> anyhow::Result<()> {
        let hit = self.hits.get(place);
        self.list.select(hit.map(|_| place));
        self.preview = match hit.map(|hit| (hit.entry.path.clone(), hit.line)) {
            Some((path, line)) => self.read(&path, line)?,
            None => None,
        };
        Ok(())
    }

    fn read(&mut self, path: &str, line: Option<usize>) -> anyhow::Result<Option<Page>> {
        let page = Page::open(self.root, self.cfg, path, line)?;
        if page.is_none() {
            self.note = Some(format!("{path} is gone, Ctrl-R reads the wiki again"));
        }
        Ok(page)
    }

    fn open(&mut self, path: &str, line: Option<usize>) -> anyhow::Result<()> {
        let page = self.read(path, line)?;
        self.views.extend(page.map(View::Page));
        Ok(())
    }

    // shows the entry at `path` with its neighbors, reached over `trail`
    fn walk_to(&mut self, path: &str, trail: Vec<Page>) -> anyhow::Result<()> {
        if let Some(center) = self.read(path, None)? {
            let mut walk = Walk {
                center,
                trail,
                neighbors: Default::default(),
                states: Default::default(),
                focus: 0,
            };
            walk.look_around(&self.wiki, None);
            self.views.push(View::Walk(walk));
        }
        Ok(())
    }

    /// Does what `key` stands for on the screen
    pub(super) fn press(&mut self, key: KeyEvent) -> anyhow::Result<Act> {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let code = match key.code {
            KeyCode::Char('c') if ctrl => return Ok(Act::Quit),
            KeyCode::Char('p') if ctrl => KeyCode::Up,
            KeyCode::Char('n') if ctrl => KeyCode::Down,
            KeyCode::Char('u') if ctrl => KeyCode::PageUp,
            KeyCode::Char('d') if ctrl => KeyCode::PageDown,
            code => code,
        };
        let results = self.views.is_empty();
        if let KeyCode::Char(c) = code
            && results
            && !ctrl
            && !(c == '?' && self.line.is_empty())
        {
            self.note = None;
            self.line.push(c);
            self.changed = true;
            return Ok(Act::Stay);
        }
        // the keys typed before this one come first
        self.settle()?;
        self.note = None;
        match code {
            KeyCode::Char('r') if ctrl => self.reload()?,
            KeyCode::Char('l') if ctrl && results => {
                if let Some(page) = &self.preview {
                    self.walk_to(&page.path.clone(), Vec::new())?;
                }
            }
            KeyCode::Char('w') if ctrl && results => {
                let kept = self.line.trim_end().rfind(' ').map_or(0, |at| at + 1);
                self.line.truncate(kept);
                self.changed = true;
            }
            KeyCode::Char(_) if ctrl => {}
            KeyCode::Esc if !results => drop(self.views.pop()),
            KeyCode::F(1) | KeyCode::Char('?') => self.views.push(View::Help),
            code => return self.act(code),
        }
        Ok(Act::Stay)
    }

    fn act(&mut self, code: KeyCode) -> anyhow::Result<Act> {
        match self.views.pop() {
            None => return self.act_on_results(code),
            Some(View::Help) => {}
            Some(View::Page(mut page)) => {
                page.scroll(step(code, page.height));
                let (path, line) = (page.path.clone(), page.line());
                self.views.push(View::Page(page));
                match code {
                    KeyCode::Char('e') => return Ok(Act::Edit(path, line)),
                    KeyCode::Char('l') => self.walk_to(&path, Vec::new())?,
                    _ => {}
                }
            }
            Some(View::Walk(walk)) => return self.act_on_walk(code, walk),
        }
        Ok(Act::Stay)
    }

    fn act_on_walk(&mut self, code: KeyCode, mut walk: Walk) -> anyhow::Result<Act> {
        let next = walk.states[walk.focus].selected();
        match code {
            KeyCode::Enter => {
                if let Some(at) = next
                    && let Some(center) =
                        self.read(&walk.neighbors[walk.focus][at].entry.path, None)?
                {
                    walk.trail.push(replace(&mut walk.center, center));
                    walk.look_around(&self.wiki, None);
                }
            }
            KeyCode::Backspace => {
                if let Some(center) = walk.trail.pop() {
                    let left = replace(&mut walk.center, center);
                    walk.look_around(&self.wiki, Some(&left.path));
                }
            }
            KeyCode::Left => walk.focus = 0,
            KeyCode::Right => walk.focus = 1,
            KeyCode::Char('o') => {}
            code => {
                let len = walk.neighbors[walk.focus].len();
                move_in(&mut walk.states[walk.focus], len, step(code, PAGE));
            }
        }
        let center = walk.center.path.clone();
        self.views.push(View::Walk(walk));
        if code == KeyCode::Char('o') {
            self.open(&center, None)?;
        }
        Ok(Act::Stay)
    }

    fn act_on_results(&mut self, code: KeyCode) -> anyhow::Result<Act> {
        match code {
            KeyCode::Esc if self.line.is_empty() => return Ok(Act::Quit),
            KeyCode::Esc => {
                self.line.clear();
                self.changed = true;
            }
            KeyCode::Backspace => self.changed = self.line.pop().is_some(),
            KeyCode::Enter => {
                let hit = self.list.selected().map(|at| &self.hits[at]);
                if let Some((path, line)) = hit.map(|hit| (hit.entry.path.clone(), hit.line)) {
                    self.open(&path, line)?;
                }
            }
            KeyCode::PageUp | KeyCode::PageDown if self.wide => {
                if let Some(page) = &mut self.preview {
                    page.scroll(step(code, page.height));
                }
            }
            code => {
                let before = self.list.selected();
                move_in(&mut self.list, self.hits.len(), step(code, PAGE));
                if let Some(at) = self.list.selected().filter(|&at| Some(at) != before) {
                    self.select(at)?;
                }
            }
        }
        Ok(Act::Stay)
    }
}

// how far a key moves, where a page has `page` rows
fn step(code: KeyCode, page: usize) -> isize {
    let page = page.saturating_sub(2).max(1) as isize;
    match code {
        KeyCode::Up | KeyCode::Char('k') => -1,
        KeyCode::Down | KeyCode::Char('j') => 1,
        KeyCode::PageUp => -page,
        KeyCode::PageDown => page,
        KeyCode::Char('g') | KeyCode::Home => isize::MIN,
        KeyCode::Char('G') | KeyCode::End => isize::MAX,
        _ => 0,
    }
}

fn move_in(list: &mut ListState, len: usize, by: isize) {
    if let (Some(at), Some(last)) = (list.selected(), len.checked_sub(1)) {
        list.select(Some(at.saturating_add_signed(by).min(last)));
    }
}

// what the results alone do not tell
fn remark(found: &Found) -> Option<String> {
    if let Some(expanded) = found.expanded.first() {
        let word = &expanded.word;
        return Some(match &expanded.searched[..] {
            [] => format!("Nothing holds {word}"),
            searched => format!("Nothing holds {word}, searched {}", searched.join(", ")),
        });
    }
    match found.hidden_entries {
        0 => found.hits.is_empty().then(|| "No match".to_owned()),
        n => Some(format!(
            "{n} stale or superseded left out, --status any shows all"
        )),
    }
}

/// The words to mark in an entry
pub(super) struct Marks {
    analyzer: TextAnalyzer,
    terms: HashSet<String>,
}

impl Marks {
    fn new(index: &SearchIndex) -> anyhow::Result<Marks> {
        Ok(Marks {
            analyzer: index.index.tokenizer_for_field(index.fields.body)?,
            terms: HashSet::new(),
        })
    }

    // takes the terms of `text`, without those that most of the wiki holds unless there are no others
    fn look_for(&mut self, index: &SearchIndex, text: &str, found: &Found) -> anyhow::Result<()> {
        let common = (index.searcher.num_docs() / 4).max(50);
        let mut rare = HashSet::new();
        for (_, term) in self.tokens(text) {
            let indexed = Term::from_field_text(index.fields.body, &term);
            if index.searcher.doc_freq(&indexed)? < common {
                rare.insert(term.clone());
            }
            self.terms.insert(term);
        }
        if !rare.is_empty() {
            self.terms = rare;
        }
        let searched = found.expanded.iter().flat_map(|word| &word.searched);
        self.terms.extend(searched.cloned());
        Ok(())
    }

    /// Where `text` has one of the words, in bytes
    pub(super) fn find(&mut self, text: &str) -> Vec<Range<usize>> {
        if self.terms.is_empty() {
            return Vec::new();
        }
        let mut tokens = self.tokens(text);
        tokens.retain(|(_, term)| self.terms.contains(term));
        tokens.into_iter().map(|(range, _)| range).collect()
    }

    fn tokens(&mut self, text: &str) -> Vec<(Range<usize>, String)> {
        let mut out = Vec::new();
        self.analyzer.token_stream(text).process(&mut |token| {
            out.push((token.offset_from..token.offset_to, token.text.clone()));
        });
        out
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use tempfile::TempDir;

    use super::super::draw::draw;
    use super::*;

    struct Fixture {
        dir: TempDir,
        cfg: Config,
    }

    impl Fixture {
        fn new() -> Fixture {
            let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/wiki");
            let wiki = Fixture {
                dir: TempDir::new().unwrap(),
                cfg: Config::load(&fixture).unwrap(),
            };
            let filler = "\nfiller\n".repeat(60);
            for (path, title, day, status, body) in [
                (
                    "projects/alpha/one.md",
                    "One",
                    1,
                    "active",
                    "[two](two.md#far) [gone](gone.md)",
                ),
                (
                    "projects/alpha/two.md",
                    "Two",
                    2,
                    "stale",
                    &*format!("{filler}\n# Far\n\nwalrus [one](one.md)\n{filler}"),
                ),
                (
                    "projects/beta/three.md",
                    "Three",
                    3,
                    "active",
                    "a heron, [one](../alpha/one.md)",
                ),
            ] {
                let project = path.split('/').nth(1).unwrap();
                let text = format!(
                    "---\ntitle: {title}\nkind: fact\nproject: {project}\ntags: [t]\nauthors: [Test Author]\ncreated: 2026-01-01\nupdated: 2026-01-0{day}\nstatus: {status}\n---\n\n{body}\n"
                );
                let path = wiki.dir.path().join("wiki").join(path);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, text).unwrap();
            }
            wiki
        }

        fn root(&self) -> PathBuf {
            self.dir.path().join("wiki")
        }

        fn app<'a>(&'a self, root: &'a Path) -> App<'a> {
            App::new(root, &self.cfg, self.dir.path().join("cache")).unwrap()
        }
    }

    fn screen(app: &mut App, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| draw(frame, app)).unwrap();
        terminal.backend().to_string()
    }

    fn press(app: &mut App, code: KeyCode) -> Act {
        let act = app.press(code.into()).unwrap();
        app.settle().unwrap();
        act
    }

    fn enter(app: &mut App, text: &str) {
        for c in text.chars() {
            press(app, KeyCode::Char(c));
        }
    }

    fn titles(app: &App) -> Vec<String> {
        let title = |hit: &Hit| hit.entry.title.clone();
        app.hits.iter().map(title).collect()
    }

    // the title of the entry in the full view
    fn opened<'a>(app: &'a App) -> &'a str {
        match app.views.last() {
            Some(View::Page(page)) => &page.title,
            _ => panic!("expected an entry"),
        }
    }

    type Column<'a> = Vec<(&'a str, bool)>;

    // the center of the walk and the titles on both sides, each with whether it links both ways
    fn walked<'a>(app: &'a App) -> (&'a str, Column<'a>, Column<'a>) {
        let Some(View::Walk(walk)) = app.views.last() else {
            panic!("expected a walk");
        };
        let titles = |side: usize| {
            let column = walk.neighbors[side].iter();
            column.map(|n| (n.entry.title.as_str(), n.both)).collect()
        };
        (&walk.center.title, titles(0), titles(1))
    }

    #[test]
    fn filters_in_the_line() {
        let wiki = Fixture::new();
        let root = wiki.root();
        let mut app = wiki.app(&root);
        assert_eq!(titles(&app), ["Three", "Two", "One"]);
        enter(&mut app, "-p alpha");
        assert_eq!(titles(&app), ["Two", "One"]);
        // the results stay while a filter is half typed or unknown
        for (typed, note) in [
            (" --kind", "a value is required"),
            (" fa", "Unknown kind fa"),
        ] {
            enter(&mut app, typed);
            assert_eq!(titles(&app), ["Two", "One"]);
            let shown = app.note.clone().unwrap_or_default();
            assert!(shown.contains(note), "{shown}");
        }
        enter(&mut app, "ct walrus");
        assert_eq!(titles(&app), [""; 0]);
        assert!(
            app.note
                .as_ref()
                .is_some_and(|note| note.contains("--status any"))
        );
        enter(&mut app, " --status any");
        assert_eq!(titles(&app), ["Two"]);
        // the first Esc clears the line, the second one quits
        assert_eq!(press(&mut app, KeyCode::Esc), Act::Stay);
        assert_eq!(titles(&app).len(), 3);
        assert_eq!(press(&mut app, KeyCode::Esc), Act::Quit);
    }

    #[test]
    fn one_pane_on_a_narrow_terminal() {
        let wiki = Fixture::new();
        let root = wiki.root();
        let mut app = wiki.app(&root);
        enter(&mut app, "walrus --status any");
        // the entry is scrolled to the section of the match
        let wide = screen(&mut app, 100, 24);
        assert!(wide.contains("# Far") && wide.contains("walrus"), "{wide}");
        let narrow = screen(&mut app, 99, 24);
        assert!(
            narrow.contains("Two") && !narrow.contains("# Far"),
            "{narrow}"
        );
        press(&mut app, KeyCode::Enter);
        let open = screen(&mut app, 99, 24);
        assert!(
            open.contains("# Far") && !open.contains("> walrus"),
            "{open}"
        );
        // nothing panics on a terminal without room
        for view in [KeyCode::Null, KeyCode::Char('l'), KeyCode::Char('?')] {
            press(&mut app, view);
            for (width, height) in [(1, 1), (5, 3), (30, 6)] {
                screen(&mut app, width, height);
            }
        }
    }

    #[test]
    fn a_walk_there_and_back() {
        let wiki = Fixture::new();
        let root = wiki.root();
        let mut app = wiki.app(&root);
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Down);
        let ctrl_l = KeyEvent::new(KeyCode::Char('l'), KeyModifiers::CONTROL);
        app.press(ctrl_l).unwrap();
        // the entry of the center's own project is first, though the other one sorts before it by date
        assert_eq!(
            walked(&app),
            (
                "One",
                vec![("Two", true), ("Three", false)],
                vec![("Two", true)]
            )
        );
        let wide = screen(&mut app, 120, 24);
        for text in ["Linked from 2", "Links to 1", "Three", "<->", "[two]"] {
            assert!(wide.contains(text), "{text} in {wide}");
        }
        let narrow = screen(&mut app, 80, 24);
        assert_eq!(narrow.matches("<->").count(), 1, "{narrow}");
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Enter);
        assert_eq!(walked(&app), ("Three", vec![], vec![("One", false)]));
        assert!(screen(&mut app, 80, 24).contains("One > Three"));
        press(&mut app, KeyCode::Char('o'));
        assert_eq!(opened(&app), "Three");
        press(&mut app, KeyCode::Esc);
        // back at the entry it came from, with the keys on the one it left
        press(&mut app, KeyCode::Backspace);
        press(&mut app, KeyCode::Backspace);
        assert_eq!(walked(&app).0, "One");
        press(&mut app, KeyCode::Enter);
        assert_eq!(walked(&app).0, "Three");
        press(&mut app, KeyCode::Esc);
        assert!(app.views.is_empty());
    }

    #[test]
    fn an_entry_deleted_while_open() {
        let wiki = Fixture::new();
        let root = wiki.root();
        let mut app = wiki.app(&root);
        press(&mut app, KeyCode::Enter);
        assert_eq!(opened(&app), "Three");
        fs::remove_file(root.join("projects/beta/three.md")).unwrap();
        assert!(screen(&mut app, 80, 24).contains("heron"));
        app.reload().unwrap();
        assert!(app.views.is_empty());
        assert!(
            app.note
                .as_ref()
                .is_some_and(|note| note.contains("is gone"))
        );
        assert_eq!(titles(&app), ["Two", "One"]);
        // one that is still listed does not open
        fs::remove_file(root.join("projects/alpha/two.md")).unwrap();
        press(&mut app, KeyCode::Enter);
        assert!(app.views.is_empty() && app.note.is_some());
        // a half typed filter keeps the results of the wiki as it was
        enter(&mut app, "--kind");
        app.reload().unwrap();
        assert_eq!(titles(&app), ["Two", "One"]);
        screen(&mut app, 160, 24);
    }
}
