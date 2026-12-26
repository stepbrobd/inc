//! The frames of the browser, in the dark colors of Nord

use std::env;
use std::sync::LazyLock;

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Constraint::{self, Fill, Length, Min, Percentage};
use ratatui::layout::{Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::symbols;
use ratatui::text::{Line, Span};
use ratatui::widgets::{List, ListItem, ListState, Paragraph};

use super::app::{App, View, Walk};
use super::marks::Marks;
use super::page::{Page, wrap};
use crate::commands::list;
use crate::entry::Entry;

const SELECTED: Color = Color::from_u32(0x434c5e);
const RULE: Color = Color::from_u32(0x4c566a);
pub(super) const DIM: Color = Color::from_u32(0x7b88a1);
const TEXT: Color = Color::from_u32(0xd8dee9);
const BRIGHT: Color = Color::from_u32(0xeceff4);
pub(super) const CYAN: Color = Color::from_u32(0x88c0d0);
pub(super) const BLUE: Color = Color::from_u32(0x81a1c1);
const RED: Color = Color::from_u32(0xbf616a);
const YELLOW: Color = Color::from_u32(0xebcb8b);
pub(super) const CODE: Color = Color::from_u32(0xa3be8c);

/// Columns from which the list and the entry are side by side
const WIDE: u16 = 100;

static NO_COLOR: LazyLock<bool> =
    LazyLock::new(|| env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty()));

/// Titles in the line of the path walked
const STEP_WIDTH: usize = 30;

const KEYS: &str = "\
Results
  letters          Search as you type, \"in quotes\" for a phrase
  -p NAME          Only this project, also --kind K, --tag T, --status S
  Enter            Open the entry
  Ctrl-L           Walk along its links
  Esc              Clear the line, then quit
Entry
  j k g G          Down, up, to the start, to the end
  l                Walk along its links
  e                Edit at this line in $EDITOR
Walk along the links
  Left Right       What links to the entry in the middle, what it links to
  Enter            Put the selected entry in the middle
  <->              Marks an entry that links both ways
  Backspace        Back along the path
  o                Open the entry in the middle
Everywhere
  Up Down          Move, also Ctrl-P and Ctrl-N
  PageUp PageDown  Scroll, also Ctrl-U and Ctrl-D
  Esc              Go back
  Ctrl-R           Read the wiki again
  Ctrl-C           Quit";

pub(super) fn draw(frame: &mut Frame, app: &mut App) {
    let [area, bar] = rows(frame.area(), [Min(0), Length(1)]);
    let (keys, place) = match app.views.last_mut() {
        None => {
            let place = list_screen(frame, area, app);
            ("Enter open  Ctrl-L links  F1 keys  Esc quit", place)
        }
        Some(View::Page(page)) => {
            page_pane(frame, area, page, &mut app.marks);
            let place = match page.rows.len().saturating_sub(page.height) {
                0 => String::new(),
                last => format!("{}%", page.top * 100 / last),
            };
            ("Esc back  l links  e edit  ? keys", place)
        }
        Some(View::Walk(walk)) => {
            walk_screen(frame, area, walk);
            let place = walk.states[walk.focus].selected();
            let len = walk.neighbors[walk.focus].len();
            let place = format!("{}/{len}", place.map_or(0, |at| at + 1));
            (
                "Enter go there  Backspace back  o open  Esc leave  ? keys",
                place,
            )
        }
        Some(View::Help) => {
            frame.render_widget(Paragraph::new(KEYS).fg(TEXT), area);
            ("Esc back", String::new())
        }
    };
    let left = match &app.note {
        Some(note) => note.as_str().fg(YELLOW),
        None => keys.fg(DIM),
    };
    let width = place.len() as u16;
    let [left_area, _, place_area] = columns(bar, [Min(0), Length(2), Length(width)]);
    frame.render_widget(left, left_area);
    frame.render_widget(place.fg(DIM), place_area);
    if *NO_COLOR {
        without_color(frame.buffer_mut());
    }
}

fn rows<const N: usize>(area: Rect, sizes: [Constraint; N]) -> [Rect; N] {
    Layout::vertical(sizes).areas(area)
}

fn columns<const N: usize>(area: Rect, sizes: [Constraint; N]) -> [Rect; N] {
    Layout::horizontal(sizes).areas(area)
}

// attributes in the place of the colors that tell something
fn without_color(buffer: &mut Buffer) {
    for cell in &mut buffer.content {
        if cell.bg == SELECTED || cell.fg == YELLOW {
            cell.modifier.insert(Modifier::REVERSED);
        }
        cell.fg = Color::Reset;
        cell.bg = Color::Reset;
    }
}

// the search line, the results and the selected entry, and where the selection is
fn list_screen(frame: &mut Frame, area: Rect, app: &mut App) -> String {
    let [input, _, area] = rows(area, [Length(1), Length(1), Min(0)]);
    let [prompt, input] = columns(input, [Length(2), Min(0)]);
    frame.render_widget("> ".fg(CYAN).bold(), prompt);
    let end = Span::raw(&app.line).width() as u16;
    let hidden = (end + 1).saturating_sub(input.width);
    let line = if app.line.is_empty() {
        "Search, or filter with -p NAME, --kind K, --tag T, --status S".fg(DIM)
    } else {
        app.line.as_str().fg(BRIGHT)
    };
    frame.render_widget(Paragraph::new(line).scroll((0, hidden)), input);
    frame.set_cursor_position((input.x + end - hidden, input.y));

    app.wide = area.width >= WIDE;
    let mut results = area;
    if app.wide {
        let sizes = [Percentage(40), Length(1), Length(1), Length(1), Min(0)];
        let [left, _, rule, _, right] = columns(area, sizes);
        results = left;
        let lines = vec![Line::raw(symbols::line::VERTICAL); rule.height.into()];
        frame.render_widget(Paragraph::new(lines).fg(RULE), rule);
        if let Some(page) = &mut app.preview {
            page_pane(frame, right, page, &mut app.marks);
        }
    }
    let items = app
        .hits
        .iter()
        .map(|hit| result(&hit.entry, "", results.width));
    show_list(frame, results, items.collect(), &mut app.list, true);
    let place = app.list.selected().map_or(0, |at| at + 1);
    format!("{place}/{}", app.hits.len())
}

// two rows for an entry, with `mark` before its fields
fn result<'a>(entry: &'a Entry, mark: &'a str, width: u16) -> ListItem<'a> {
    let hidden = entry.hidden();
    let title = list::known(&entry.title).unwrap_or(&entry.path);
    let title = cut(title, usize::from(width).saturating_sub(2));
    let place = match (&entry.project, &entry.component) {
        (Some(project), Some(component)) => format!("{project}/{component}"),
        (Some(project), None) => project.clone(),
        (None, _) => entry.path.split('/').next().unwrap_or_default().to_owned(),
    };
    let about = format!("{}  {}  {place}  ", entry.updated, entry.kind);
    let status = hidden.unwrap_or_default().fg(RED);
    let color = if hidden.is_some() { DIM } else { TEXT };
    ListItem::new(vec![
        Line::styled(format!(" {title}"), color),
        Line::from(vec!["  ".into(), mark.fg(CYAN), about.fg(DIM), status]),
    ])
}

// `text`, or as much of it as fits with an ellipsis
fn cut(text: &str, width: usize) -> String {
    let text = Span::raw(text);
    if text.width() <= width {
        return text.content.into_owned();
    }
    let mut used = 3;
    let glyphs = text
        .styled_graphemes(Style::new())
        .map(|glyph| glyph.symbol);
    let kept = glyphs.take_while(|glyph| {
        used += Span::raw(*glyph).width();
        used <= width
    });
    kept.chain(["..."]).collect()
}

fn show_list(
    frame: &mut Frame,
    area: Rect,
    items: Vec<ListItem>,
    state: &mut ListState,
    focus: bool,
) {
    let selected = Style::new().bg(if focus { SELECTED } else { Color::Reset });
    frame.render_stateful_widget(List::new(items).highlight_style(selected), area, state);
}

// the title, the path and the fields of an entry, and the area below
fn head(frame: &mut Frame, area: Rect, page: &Page) -> Rect {
    let title = page.title.as_str().fg(BRIGHT).bold();
    let mut lines = wrap(&[title], 0, area.width.into());
    lines.extend([&page.path, &page.meta].map(|text| Line::styled(text.clone(), DIM)));
    let [head, body] = rows(area, [Length(lines.len() as u16 + 1), Min(0)]);
    frame.render_widget(Paragraph::new(lines), head);
    body
}

fn page_pane(frame: &mut Frame, area: Rect, page: &mut Page, marks: &mut Marks) {
    let body = head(frame, area, page);
    page.fit(body.width.into(), body.height.into());
    for (area, row) in body.rows().zip(&page.rows[page.top..]) {
        frame.render_widget(row.text.clone().fg(TEXT), area);
        let text = row.text.to_string();
        for range in marks.find(&text) {
            let before = Span::raw(&text[..range.start]).width() as u16;
            let width = Span::raw(&text[range]).width() as u16;
            let mark = Rect::new(area.x + before, area.y, width, 1).intersection(area);
            let style = Style::new().fg(YELLOW).bold();
            frame.buffer_mut().set_style(mark, style);
        }
    }
}

// the entry in the middle, what links to it on the left and what it links to on the right
fn walk_screen(frame: &mut Frame, area: Rect, walk: &mut Walk) {
    let [path, _, area] = rows(area, [Length(1), Length(1), Min(0)]);
    let pages = walk.trail.iter().chain([&walk.center]);
    let mut titles: Vec<String> = pages.map(|page| cut(&page.title, STEP_WIDTH)).collect();
    // the start of a long path goes
    while titles.len() > 1 && Span::raw(titles.join(" > ")).width() > path.width.into() {
        titles.remove(0);
    }
    frame.render_widget(titles.join(" > ").fg(DIM), path);
    if area.width < WIDE {
        let [center, about, _, area] = rows(area, [Length(1), Length(1), Length(1), Min(0)]);
        let title = cut(&walk.center.title, center.width.into());
        frame.render_widget(title.fg(BRIGHT).bold(), center);
        frame.render_widget(walk.center.path.as_str().fg(DIM), about);
        let [heads, list] = rows(area, [Length(1), Min(0)]);
        for (side, head) in columns(heads, [Fill(1); 2]).into_iter().enumerate() {
            neighbors_head(frame, head, walk, side);
        }
        return neighbors(frame, list, walk, walk.focus);
    }
    let sizes = [Fill(1), Length(5), Fill(1), Length(5), Fill(1)];
    let [from, left, center, right, to] = columns(area, sizes);
    for (side, area, gap) in [(0, from, left), (1, to, right)] {
        let [head, area] = rows(area, [Length(1), Min(0)]);
        neighbors_head(frame, head, walk, side);
        neighbors(frame, area, walk, side);
        // an arrow at the selected neighbor, in the direction of its link
        let state = &walk.states[side];
        if let Some(at) = state.selected() {
            let row = area.y + at.saturating_sub(state.offset()) as u16 * 2;
            let color = if side == walk.focus { CYAN } else { RULE };
            let arrow = Rect::new(gap.x, row, gap.width, 1).intersection(gap);
            frame.render_widget(" --> ".fg(color), arrow);
        }
    }
    let body = head(frame, center, &walk.center);
    walk.center.fit(body.width.into(), body.height.into());
    let lead: Vec<Line> = walk.center.lead().map(|row| row.text.clone()).collect();
    frame.render_widget(Paragraph::new(lead).fg(TEXT), body);
}

fn neighbors_head(frame: &mut Frame, area: Rect, walk: &Walk, side: usize) {
    let name = ["Linked from", "Links to"][side];
    let text = format!("{name} {}", walk.neighbors[side].len());
    let color = if side == walk.focus { CYAN } else { DIM };
    frame.render_widget(text.fg(color).bold(), area);
}

fn neighbors(frame: &mut Frame, area: Rect, walk: &mut Walk, side: usize) {
    let items = walk.neighbors[side].iter().map(|neighbor| {
        let mark = if neighbor.both { "<->  " } else { "" };
        result(&neighbor.entry, mark, area.width)
    });
    let (items, focus) = (items.collect(), side == walk.focus);
    show_list(frame, area, items, &mut walk.states[side], focus);
}
