//! Cached CommonMark parsing and a native GPUI preview. No web view is needed.

use std::ops::Range;

use gpui::{
    AnyElement, Div, FontStyle, FontWeight, InteractiveText, IntoElement, Pixels, ScrollHandle,
    SharedString, Stateful, StrikethroughStyle, StyledText, TextRun, UnderlineStyle, div, font,
    point, prelude::*, px,
};
use pulldown_cmark::{Alignment, Event, HeadingLevel, Options, Parser, Tag};

use crate::theme::{MONO_FONT, Theme, UI_FONT};

#[derive(Debug)]
struct Node {
    event: Event<'static>,
    children: Vec<Node>,
}

fn parse_nodes(events: &mut impl Iterator<Item = Event<'static>>) -> Vec<Node> {
    let mut nodes = Vec::new();
    while let Some(event) = events.next() {
        if matches!(event, Event::End(_)) {
            break;
        }
        let children = if matches!(event, Event::Start(_)) {
            parse_nodes(events)
        } else {
            Vec::new()
        };
        nodes.push(Node { event, children });
    }
    nodes
}

#[derive(Default)]
pub struct MarkdownPreview {
    pub open: bool,
    pub scroll: ScrollHandle,
    nodes: Vec<Node>,
    dirty: bool,
}

impl MarkdownPreview {
    pub fn invalidate(&mut self) {
        self.dirty = true;
    }

    pub fn reset_scroll(&self) {
        self.scroll.set_offset(point(px(0.0), px(0.0)));
    }

    pub fn render(&mut self, source: &str, theme: &Theme, font_size: Pixels) -> Stateful<Div> {
        // Cursor movement, selection and scrolling do not reparse the buffer.
        // All buffer mutations invalidate this cache, including undo and IME.
        if self.dirty {
            let options =
                Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
            self.nodes = parse_nodes(&mut Parser::new_ext(source, options).map(Event::into_static));
            self.dirty = false;
        }

        let mut renderer = Renderer { theme, next_id: 0 };
        let body = if self.nodes.is_empty() {
            div()
                .text_color(theme.faint)
                .child("Start writing Markdown to see a preview.")
        } else {
            renderer.blocks(&self.nodes)
        };

        div()
            .id("markdown-preview")
            .debug_selector(|| "markdown-preview".into())
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .border_l_1()
            .border_color(theme.border)
            .bg(theme.panel)
            .text_color(theme.text)
            .font_family(UI_FONT)
            .text_size(font_size)
            .line_height(font_size * 1.6)
            .child(
                div()
                    .flex_shrink_0()
                    .px_4()
                    .py_2()
                    .border_b_1()
                    .border_color(theme.border)
                    .text_size(px(11.0))
                    .text_color(theme.dim)
                    .child("MARKDOWN PREVIEW"),
            )
            .child(
                div()
                    .id("markdown-preview-scroll")
                    .debug_selector(|| "markdown-preview-scroll".into())
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .p_5()
                    .child(body),
            )
    }

    #[cfg(test)]
    pub fn rendered_text(&self) -> String {
        fn collect(nodes: &[Node], result: &mut String) {
            for node in nodes {
                match &node.event {
                    Event::Text(text) | Event::Code(text) => result.push_str(text),
                    _ => {}
                }
                collect(&node.children, result);
            }
        }
        let mut text = String::new();
        collect(&self.nodes, &mut text);
        text
    }
}

struct Renderer<'a> {
    theme: &'a Theme,
    next_id: usize,
}

impl Renderer<'_> {
    fn id(&mut self) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn blocks(&mut self, nodes: &[Node]) -> Div {
        let mut column = div().flex().flex_col().gap_3().w_full().min_w_0();
        let mut inline_start = 0;
        for (index, node) in nodes.iter().enumerate() {
            if is_block(node) {
                if inline_start < index {
                    column = column.child(self.inline(&nodes[inline_start..index], false));
                }
                column = column.child(self.block(node));
                inline_start = index + 1;
            }
        }
        if inline_start < nodes.len() {
            column = column.child(self.inline(&nodes[inline_start..], false));
        }
        column
    }

    fn block(&mut self, node: &Node) -> AnyElement {
        let theme = self.theme;
        match &node.event {
            Event::Start(Tag::Paragraph) => self.inline(&node.children, false).into_any_element(),
            Event::Start(Tag::Heading { level, .. }) => {
                let size = match level {
                    HeadingLevel::H1 => 28.0,
                    HeadingLevel::H2 => 23.0,
                    HeadingLevel::H3 => 19.0,
                    HeadingLevel::H4 => 17.0,
                    HeadingLevel::H5 | HeadingLevel::H6 => 15.0,
                };
                div()
                    .mt_2()
                    .text_size(px(size))
                    .line_height(px(size * 1.35))
                    .when(matches!(level, HeadingLevel::H1 | HeadingLevel::H2), |el| {
                        el.pb_2().border_b_1().border_color(theme.border)
                    })
                    .child(self.inline(&node.children, true))
                    .into_any_element()
            }
            Event::Start(Tag::BlockQuote(_)) => div()
                .pl_3()
                .border_l_2()
                .border_color(theme.accent)
                .child(self.blocks(&node.children))
                .into_any_element(),
            Event::Start(Tag::CodeBlock(_) | Tag::HtmlBlock) => {
                let mut rich = RichText::default();
                let mut run = base_run(theme, false);
                run.font = font(MONO_FONT);
                rich.append_nodes(&node.children, &run, theme, true);
                div()
                    .id(("markdown-code", self.id()))
                    .w_full()
                    .overflow_x_scroll()
                    .p_3()
                    .rounded_md()
                    .bg(theme.bg)
                    .child(
                        div()
                            .whitespace_nowrap()
                            .child(StyledText::new(rich.text).with_runs(rich.runs)),
                    )
                    .into_any_element()
            }
            Event::Start(Tag::List(start)) => {
                let mut list = div().flex().flex_col().gap_2().w_full();
                for (index, item) in node.children.iter().enumerate() {
                    let marker = start
                        .map(|number| format!("{}.", number.saturating_add(index as u64)))
                        .unwrap_or_else(|| "•".to_owned());
                    list = list.child(
                        div()
                            .flex()
                            .items_start()
                            .gap_2()
                            .child(
                                div()
                                    .min_w(px(24.0))
                                    .text_right()
                                    .text_color(theme.dim)
                                    .child(marker),
                            )
                            .child(div().flex_1().min_w_0().child(self.blocks(&item.children))),
                    );
                }
                list.into_any_element()
            }
            Event::Start(Tag::Table(alignments)) => {
                let mut table = div()
                    .w_full()
                    .border_1()
                    .border_color(theme.border)
                    .rounded_md();
                for row in &node.children {
                    let header = matches!(row.event, Event::Start(Tag::TableHead));
                    let mut row_el = div().flex().w_full().when(header, |el| el.bg(theme.hover));
                    for (index, cell) in row.children.iter().enumerate() {
                        let alignment = alignments.get(index).copied().unwrap_or(Alignment::None);
                        row_el = row_el.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .p_2()
                                .border_b_1()
                                .border_color(theme.border)
                                .when(alignment == Alignment::Center, |el| el.text_center())
                                .when(alignment == Alignment::Right, |el| el.text_right())
                                .child(self.inline(&cell.children, header)),
                        );
                    }
                    table = table.child(row_el);
                }
                table.into_any_element()
            }
            Event::Rule => div().h(px(1.0)).my_2().bg(theme.border).into_any_element(),
            _ => self.blocks(&node.children).into_any_element(),
        }
    }

    fn inline(&mut self, nodes: &[Node], bold: bool) -> Div {
        let mut rich = RichText::default();
        rich.append_nodes(nodes, &base_run(self.theme, bold), self.theme, false);
        let styled = StyledText::new(SharedString::from(rich.text)).with_runs(rich.runs);
        let (ranges, urls): (Vec<_>, Vec<_>) = rich.links.into_iter().unzip();
        div().w_full().min_w_0().child(
            InteractiveText::new(("markdown-text", self.id()), styled)
                .on_click(ranges, move |index, _, cx| cx.open_url(&urls[index])),
        )
    }
}

fn is_block(node: &Node) -> bool {
    matches!(
        node.event,
        Event::Rule
            | Event::Start(
                Tag::Paragraph
                    | Tag::Heading { .. }
                    | Tag::BlockQuote(_)
                    | Tag::CodeBlock(_)
                    | Tag::HtmlBlock
                    | Tag::List(_)
                    | Tag::Table(_)
            )
    )
}

fn base_run(theme: &Theme, bold: bool) -> TextRun {
    let mut font = font(UI_FONT);
    if bold {
        font.weight = FontWeight::BOLD;
    }
    TextRun {
        len: 0,
        font,
        color: theme.text,
        background_color: None,
        underline: None,
        strikethrough: None,
    }
}

#[derive(Default)]
struct RichText {
    text: String,
    runs: Vec<TextRun>,
    links: Vec<(Range<usize>, String)>,
}

impl RichText {
    fn push(&mut self, text: &str, style: &TextRun) {
        if text.is_empty() {
            return;
        }
        self.text.push_str(text);
        let mut run = style.clone();
        run.len = text.len();
        self.runs.push(run);
    }

    fn append_nodes(&mut self, nodes: &[Node], style: &TextRun, theme: &Theme, literal: bool) {
        for node in nodes {
            let mut run = style.clone();
            match &node.event {
                Event::Text(text) | Event::Html(text) | Event::InlineHtml(text) => {
                    self.push(text, &run)
                }
                Event::Code(text) => {
                    run.font = font(MONO_FONT);
                    run.background_color = Some(theme.hover);
                    self.push(text, &run);
                }
                Event::SoftBreak => self.push(if literal { "\n" } else { " " }, &run),
                Event::HardBreak => self.push("\n", &run),
                Event::TaskListMarker(checked) => {
                    self.push(if *checked { "☑ " } else { "☐ " }, &run)
                }
                Event::Start(tag) => {
                    let start = self.text.len();
                    match tag {
                        Tag::Strong => run.font.weight = FontWeight::BOLD,
                        Tag::Emphasis => run.font.style = FontStyle::Italic,
                        Tag::Strikethrough => {
                            run.strikethrough = Some(StrikethroughStyle {
                                thickness: px(1.0),
                                color: None,
                            });
                        }
                        Tag::Link { .. } => {
                            run.color = theme.accent;
                            run.underline = Some(UnderlineStyle {
                                thickness: px(1.0),
                                color: None,
                                wavy: false,
                            });
                        }
                        Tag::Image { .. } => {
                            run.color = theme.dim;
                            self.push("[Image: ", &run);
                        }
                        _ => {}
                    }
                    self.append_nodes(&node.children, &run, theme, literal);
                    if let Tag::Link { dest_url, .. } = tag {
                        let lower = dest_url.to_ascii_lowercase();
                        if ["https://", "http://", "mailto:"]
                            .iter()
                            .any(|prefix| lower.starts_with(prefix))
                        {
                            self.links
                                .push((start..self.text.len(), dest_url.to_string()));
                        }
                    }
                    if matches!(tag, Tag::Image { .. }) {
                        self.push("]", &run);
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_styles_preserve_unicode_and_nested_emphasis() {
        let theme = Theme::default();
        let nodes = parse_nodes(
            &mut Parser::new("**bold *café*** and `λ` [link](https://example.com)\\\nnext")
                .map(Event::into_static),
        );
        let mut rich = RichText::default();
        rich.append_nodes(&nodes[0].children, &base_run(&theme, false), &theme, false);
        assert_eq!(rich.text, "bold café and λ link\nnext");
        assert_eq!(
            rich.runs.iter().map(|run| run.len).sum::<usize>(),
            rich.text.len()
        );
        let mut offset = 0;
        for run in &rich.runs {
            let text = &rich.text[offset..offset + run.len];
            if text == "café" {
                assert_eq!(run.font.weight, FontWeight::BOLD);
                assert_eq!(run.font.style, FontStyle::Italic);
            }
            if text == "λ" {
                assert_eq!(run.font.family.as_ref(), MONO_FONT);
                assert!(run.background_color.is_some());
            }
            offset += run.len;
        }
        assert_eq!(&rich.text[rich.links[0].0.clone()], "link");
        assert_eq!(rich.links[0].1, "https://example.com");
    }

    #[test]
    fn image_alt_text_and_html_remain_visible_and_untrusted_links_are_inert() {
        let theme = Theme::default();
        let nodes = parse_nodes(
            &mut Parser::new(
                "![A cat](cat.png) <b>text</b> [bad](javascript:alert) &amp; \\*literal\\*",
            )
            .map(Event::into_static),
        );
        let mut rich = RichText::default();
        rich.append_nodes(&nodes[0].children, &base_run(&theme, false), &theme, false);
        assert_eq!(rich.text, "[Image: A cat] <b>text</b> bad & *literal*");
        assert!(rich.links.is_empty());
    }
}
