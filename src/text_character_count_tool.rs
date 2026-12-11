use gpui::prelude::FluentBuilder;
use gpui::{
    App, AppContext, ClickEvent, ClipboardItem, Context, Entity, FocusHandle, Focusable,
    InteractiveElement, ParentElement, Render, SharedString, Styled, Subscription, Window, div, px,
};

use gpui_component::{
    button::{Button, ButtonVariants},
    clipboard::Clipboard,
    h_flex,
    input::InputEvent,
    input::{Textarea, TextareaState},
    v_flex,
};

use crate::Tool;

pub struct TextCharacterCountTool {
    focus_handle: FocusHandle,
    editor: Entity<TextareaState>,
    character_count: usize,
    _subscriptions: Vec<Subscription>,
}

impl TextCharacterCountTool {
    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }

    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let editor = cx.new(|cx| {
            TextareaState::new(window, cx)
                .default_value("")
                .placeholder("Text")
        });
        let _subscriptions = vec![cx.subscribe(&editor, |this, _, e, cx| match e {
            InputEvent::Change => {
                if this.character_count > 0 {
                    this.character_count = 0;
                    cx.notify()
                }
            }
            _ => {}
        })];

        Self {
            focus_handle: cx.focus_handle(),
            editor,
            character_count: 0,
            _subscriptions,
        }
    }

    fn on_count_click(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        let value = self.editor.read(cx).value().clone();
        self.character_count = value.len();
        cx.notify();
    }

    fn on_copy_click(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        let value = self.editor.read(cx).value().clone();
        cx.write_to_clipboard(ClipboardItem::new_string(value.to_string()));
    }

    fn on_paste_click(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(clipboard) = cx.read_from_clipboard() {
            let value = clipboard.text().unwrap_or_default();
            self.editor.update(cx, |state, cx| {
                state.set_value(value, window, cx);
            })
        }
    }
}

impl Tool for TextCharacterCountTool {
    fn title() -> &'static str {
        "Text Character Count"
    }

    fn short_title() -> &'static str {
        "Character Count"
    }

    fn description() -> &'static str {
        "Counts characters in any text and display the total."
    }

    fn new_view(window: &mut Window, cx: &mut App) -> Entity<impl Render + Focusable> {
        Self::view(window, cx)
    }
}

impl Focusable for TextCharacterCountTool {
    fn focus_handle(&self, _: &gpui::App) -> gpui::FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for TextCharacterCountTool {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        let character_count = self.character_count;

        v_flex()
            .size_full()
            .gap_2()
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("count-button")
                            .label("Count")
                            .primary()
                            .on_click(cx.listener(Self::on_count_click)),
                    )
                    .child(div().px_4().when(character_count > 0, |this| {
                        this.child(
                            Clipboard::new("count-clipboard")
                                .label(format!("{} characters", character_count))
                                .value_fn({
                                    move |_, _| SharedString::from(format!("{}", character_count))
                                }),
                        )
                    }))
                    .child(
                        Button::new("copy-button")
                            .label("Copy")
                            .on_click(cx.listener(Self::on_copy_click))
                            .ml_auto(),
                    )
                    .child(
                        Button::new("paste-button")
                            .label("Paste")
                            .on_click(cx.listener(Self::on_paste_click)),
                    ),
            )
            .child(
                v_flex().id("source").w_full().flex_1().gap_2().child(
                    Textarea::new(&self.editor)
                        .h_full()
                        .font_family("Space Mono")
                        .text_size(px(15.)),
                ),
            )
    }
}
