use std::{sync::Arc, time::Duration};

use scraper::{Html, Selector};
use url::Url;

use gpui::{
    App, AppContext, ClickEvent, ClipboardItem, Context, Entity, FocusHandle, Focusable, Image,
    ImageFormat, IntoElement, ObjectFit, ParentElement, Render, SharedString, Styled, StyledImage,
    Subscription, Task, Window, div, img, prelude::FluentBuilder, px,
};

use gpui_component::{
    ActiveTheme, Disableable, StyledExt,
    button::{Button, ButtonVariants},
    clipboard::Clipboard,
    description_list::{DescriptionItem, DescriptionList},
    h_flex,
    input::{Input, InputEvent, InputState},
    v_flex,
};

use crate::Tool;

/// State of the preview image named by the page's `og:image` or `twitter:image` tag.
enum ImagePreview {
    None,
    Loading,
    Loaded(Arc<Image>),
    Failed(SharedString),
}

/// A metadata section extracted from a page, holding its title and name/value pairs.
struct Section {
    title: &'static str,
    entries: Vec<(String, String)>,
}

pub struct OpenGraphInspectorTool {
    focus_handle: FocusHandle,
    url_input: Entity<InputState>,
    loading: bool,
    error: Option<SharedString>,
    sections: Vec<Section>,
    image: ImagePreview,
    _fetch_task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl OpenGraphInspectorTool {
    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }

    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let url_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value("")
                .placeholder("https://example.com")
        });
        let _subscriptions = vec![
            cx.subscribe_in(&url_input, window, |this, _, e, window, cx| match e {
                InputEvent::PressEnter { .. } => this.fetch(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }),
        ];

        Self {
            focus_handle: cx.focus_handle(),
            url_input,
            loading: false,
            error: None,
            sections: Vec::new(),
            image: ImagePreview::None,
            _fetch_task: None,
            _subscriptions,
        }
    }

    fn fetch(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let url = normalize_url(&self.url_input.read(cx).value());
        if url.is_empty() {
            return;
        }

        self.loading = true;
        self.error = None;
        self.sections.clear();
        self.image = ImagePreview::None;
        cx.notify();

        let fetch = cx.background_spawn(async move {
            let (html, page_url) = fetch_html(&url)?;
            let sections = extract_sections(&html);
            let image_url = find_image_url(&sections, &page_url);
            anyhow::Ok((sections, image_url))
        });
        self._fetch_task = Some(cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let image_url = this
                .update(cx, |this, cx| {
                    this.loading = false;
                    let image_url = match result {
                        Ok((sections, image_url)) => {
                            this.sections = sections;
                            if this.sections.is_empty() {
                                this.error = Some("No metadata found on this page.".into());
                            }
                            image_url
                        }
                        Err(err) => {
                            this.error = Some(format!("{err:#}").into());
                            None
                        }
                    };
                    if image_url.is_some() {
                        this.image = ImagePreview::Loading;
                    }
                    cx.notify();
                    image_url
                })
                .ok()
                .flatten();

            let Some(image_url) = image_url else {
                return;
            };
            let image = cx
                .background_spawn(async move { fetch_image(&image_url) })
                .await;
            this.update(cx, |this, cx| {
                this.image = match image {
                    Ok(image) => ImagePreview::Loaded(image),
                    Err(err) => ImagePreview::Failed(format!("{err:#}").into()),
                };
                cx.notify();
            })
            .ok();
        }));
    }

    fn on_fetch_click(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.fetch(window, cx);
    }

    fn on_paste_click(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(clipboard) = cx.read_from_clipboard() {
            let value = clipboard.text().unwrap_or_default();
            self.url_input.update(cx, |state, cx| {
                state.set_value(value.trim().to_string(), window, cx);
            })
        }
    }

    fn on_copy_json_click(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        let json: serde_json::Map<String, serde_json::Value> = self
            .sections
            .iter()
            .flat_map(|section| section.entries.iter())
            .map(|(name, value)| (name.clone(), serde_json::Value::String(value.clone())))
            .collect();
        let value = serde_json::to_string_pretty(&json).unwrap_or_default();
        cx.write_to_clipboard(ClipboardItem::new_string(value));
    }
}

/// Returns the trimmed URL, prefixed with `https://` if it has no scheme.
fn normalize_url(value: &str) -> String {
    let value = value.trim();
    if value.is_empty() || value.contains("://") {
        value.to_string()
    } else {
        format!("https://{value}")
    }
}

/// Returns an HTTP agent with a request timeout.
fn http_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .build()
        .into()
}

const USER_AGENT: &str = "Mozilla/5.0 (compatible; TeenyTools OpenGraph Inspector)";

/// Fetches the document at url and returns its body along with the final URL after redirects.
fn fetch_html(url: &str) -> anyhow::Result<(String, Url)> {
    use ureq::ResponseExt;

    let mut response = http_agent()
        .get(url)
        .header("User-Agent", USER_AGENT)
        .header("Accept", "text/html,application/xhtml+xml")
        .call()?;
    let page_url = Url::parse(&response.get_uri().to_string())?;
    let html = response.body_mut().read_to_string()?;
    Ok((html, page_url))
}

/// Returns the absolute URL of the first `og:image` or `twitter:image` value, resolved against page_url.
fn find_image_url(sections: &[Section], page_url: &Url) -> Option<String> {
    let entries: Vec<_> = sections.iter().flat_map(|s| s.entries.iter()).collect();
    [
        "og:image",
        "og:image:url",
        "og:image:secure_url",
        "twitter:image",
        "twitter:image:src",
    ]
    .iter()
    .find_map(|key| {
        entries
            .iter()
            .find(|(name, value)| name.eq_ignore_ascii_case(key) && !value.is_empty())
    })
    .and_then(|(_, value)| page_url.join(value).ok())
    .map(|url| url.to_string())
}

/// Fetches the image at url and decodes its format from the response's content type or bytes.
fn fetch_image(url: &str) -> anyhow::Result<Arc<Image>> {
    let mut response = http_agent()
        .get(url)
        .header("User-Agent", USER_AGENT)
        .header("Accept", "image/*")
        .call()?;
    let content_type = response
        .headers()
        .get("Content-Type")
        .and_then(|v| v.to_str().ok())
        .map(|v| {
            v.split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .to_lowercase()
        });
    let bytes = response.body_mut().read_to_vec()?;
    let format = sniff_image_format(&bytes)
        .or_else(|| {
            content_type
                .as_deref()
                .and_then(ImageFormat::from_mime_type)
        })
        .ok_or_else(|| anyhow::anyhow!("Unsupported image format"))?;
    Ok(Arc::new(Image::from_bytes(format, bytes)))
}

/// Detects the image format from the leading bytes of the file.
fn sniff_image_format(bytes: &[u8]) -> Option<ImageFormat> {
    let format = match bytes {
        [0x89, b'P', b'N', b'G', ..] => ImageFormat::Png,
        [0xFF, 0xD8, 0xFF, ..] => ImageFormat::Jpeg,
        [b'G', b'I', b'F', b'8', ..] => ImageFormat::Gif,
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => ImageFormat::Webp,
        [b'B', b'M', ..] => ImageFormat::Bmp,
        [b'I', b'I', 0x2A, 0x00, ..] | [b'M', b'M', 0x00, 0x2A, ..] => ImageFormat::Tiff,
        [0x00, 0x00, 0x01, 0x00, ..] => ImageFormat::Ico,
        _ => {
            let head = String::from_utf8_lossy(&bytes[..bytes.len().min(512)]);
            if head.contains("<svg") {
                ImageFormat::Svg
            } else {
                return None;
            }
        }
    };
    Some(format)
}

/// Extracts the page's basic, OpenGraph, Twitter Card and other social metadata from html.
fn extract_sections(html: &str) -> Vec<Section> {
    let document = Html::parse_document(html);
    let title_selector = Selector::parse("head title").unwrap();
    let meta_selector = Selector::parse("meta[content]").unwrap();
    let link_selector = Selector::parse("link[rel][href]").unwrap();

    let mut basic = Vec::new();
    let mut opengraph = Vec::new();
    let mut twitter = Vec::new();
    let mut other = Vec::new();

    if let Some(title) = document.select(&title_selector).next() {
        let title = title.text().collect::<String>().trim().to_string();
        if !title.is_empty() {
            basic.push(("title".to_string(), title));
        }
    }

    for element in document.select(&meta_selector) {
        let attrs = element.value();
        let Some(name) = attrs.attr("property").or_else(|| attrs.attr("name")) else {
            continue;
        };
        let name = name.trim().to_string();
        let content = attrs.attr("content").unwrap_or_default().trim().to_string();
        let lower = name.to_lowercase();

        if lower.starts_with("og:") {
            opengraph.push((name, content));
        } else if lower.starts_with("twitter:") {
            twitter.push((name, content));
        } else if ["article:", "book:", "profile:", "music:", "video:", "fb:"]
            .iter()
            .any(|prefix| lower.starts_with(prefix))
        {
            other.push((name, content));
        } else if matches!(lower.as_str(), "description" | "author" | "theme-color") {
            basic.push((name, content));
        }
    }

    for element in document.select(&link_selector) {
        let attrs = element.value();
        let rel = attrs.attr("rel").unwrap_or_default().to_lowercase();
        let href = attrs.attr("href").unwrap_or_default().trim().to_string();
        if rel.split_whitespace().any(|r| r == "canonical") {
            basic.push(("canonical".to_string(), href));
        } else if rel.split_whitespace().any(|r| r == "icon") {
            basic.push(("icon".to_string(), href));
        }
    }

    [
        ("Basic", basic),
        ("OpenGraph", opengraph),
        ("Twitter Card", twitter),
        ("Other", other),
    ]
    .into_iter()
    .filter(|(_, entries)| !entries.is_empty())
    .map(|(title, entries)| Section { title, entries })
    .collect()
}

impl Tool for OpenGraphInspectorTool {
    fn title() -> &'static str {
        "OpenGraph Inspector"
    }

    fn short_title() -> &'static str {
        "OpenGraph"
    }

    fn description() -> &'static str {
        "Fetches a URL and shows its OpenGraph, Twitter Card and other metadata."
    }

    fn new_view(window: &mut Window, cx: &mut App) -> Entity<impl Render + Focusable> {
        Self::view(window, cx)
    }
}

impl Focusable for OpenGraphInspectorTool {
    fn focus_handle(&self, _: &gpui::App) -> gpui::FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for OpenGraphInspectorTool {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        let url = self.url_input.read(cx).value();

        div()
            .v_flex()
            .size_full()
            .gap_4()
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .child(Input::new(&self.url_input).font_family("Space Mono")),
                    )
                    .child(
                        Button::new("fetch-button")
                            .label("Fetch")
                            .primary()
                            .loading(self.loading)
                            .disabled(url.trim().is_empty() || self.loading)
                            .on_click(cx.listener(Self::on_fetch_click)),
                    )
                    .child(
                        Button::new("paste-button")
                            .label("Paste")
                            .on_click(cx.listener(Self::on_paste_click)),
                    )
                    .child(
                        Button::new("copy-json-button")
                            .label("Copy JSON")
                            .disabled(self.sections.is_empty())
                            .on_click(cx.listener(Self::on_copy_json_click)),
                    ),
            )
            .when_some(self.error.clone(), |this, error| {
                this.child(div().text_color(cx.theme().danger).child(error))
            })
            .map(|this| match &self.image {
                ImagePreview::None => this,
                ImagePreview::Loading => this.child(
                    div()
                        .text_color(cx.theme().muted_foreground)
                        .child("Loading image…"),
                ),
                ImagePreview::Failed(error) => this.child(
                    div()
                        .text_color(cx.theme().danger)
                        .child(format!("Could not load image: {error}")),
                ),
                ImagePreview::Loaded(image) => this.child(
                    v_flex()
                        .gap_2()
                        .child(div().font_semibold().child("Image"))
                        .child(
                            div()
                                .w(px(600.))
                                .max_w_full()
                                .h(px(315.))
                                .border_1()
                                .border_color(cx.theme().border)
                                .rounded(cx.theme().radius)
                                .overflow_hidden()
                                .child(
                                    img(image.clone())
                                        .size_full()
                                        .object_fit(ObjectFit::Contain),
                                ),
                        ),
                ),
            })
            .children(
                self.sections
                    .iter()
                    .enumerate()
                    .map(|(section_ix, section)| {
                        v_flex()
                            .gap_2()
                            .child(div().font_semibold().child(section.title))
                            .child(
                                DescriptionList::horizontal()
                                    .bordered(true)
                                    .columns(1)
                                    .label_width(px(200.))
                                    .children(section.entries.iter().enumerate().map(
                                        |(ix, (name, value))| {
                                            let value = SharedString::from(value.clone());
                                            DescriptionItem::new(name.clone()).value(
                                                h_flex()
                                                    .gap_2()
                                                    .items_start()
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .font_family("Space Mono")
                                                            .text_size(px(14.))
                                                            .child(value.clone()),
                                                    )
                                                    .child(
                                                        Clipboard::new((
                                                            "copy-value",
                                                            section_ix * 1000 + ix,
                                                        ))
                                                        .value(value),
                                                    )
                                                    .into_any_element(),
                                            )
                                        },
                                    )),
                            )
                    }),
            )
    }
}
