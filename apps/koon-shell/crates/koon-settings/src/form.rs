//! What a page shows, as cards of rows, and what happens when they are used.
//!
//! The pages ([`crate::pages`]) describe themselves with a [`Form`] whenever
//! something has changed. [`Shown`] brings the window's models up to date with
//! that and keeps the messages behind the controls.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use koon_core::icons;
use koon_m3::{Dispatch, sync_keyed, sync_model};
use slint::{Color, ComponentHandle, Image, ModelRc, SharedString, VecModel};

use crate::{
    Act, ButtonStyle, Card, Choice, Controls, Kind, Message, Row, RowKind, SettingsWindow,
};

/// The message for what a control was set to.
type With<T> = Box<dyn Fn(T) -> Message>;

enum Action {
    Press(Message),
    Toggle(With<bool>),
    /// While a slider moves, and when it is let go.
    Slide(With<f32>, Option<Message>),
    /// While text is typed, and for Enter.
    Edit(With<String>, Option<Message>),
}

/// The number of a control that does nothing.
const NONE: i32 = -1;

#[derive(Default)]
pub struct Form {
    cards: Vec<NewCard>,
    actions: Vec<Action>,
}

struct NewCard {
    key: String,
    title: String,
    rows: Vec<(Row, Vec<Choice>)>,
}

/// A button; without a message it is disabled.
#[derive(Default)]
pub struct Button {
    label: &'static str,
    icon: Option<&'static [u8]>,
    round: bool,
    style: ButtonStyle,
    message: Option<Message>,
}

impl Button {
    pub fn filled(label: &'static str, message: Option<Message>) -> Self {
        Self {
            label,
            style: ButtonStyle::Filled,
            message,
            ..Self::default()
        }
    }

    pub fn tonal(label: &'static str, message: Option<Message>) -> Self {
        Self {
            style: ButtonStyle::Tonal,
            ..Self::filled(label, message)
        }
    }

    pub fn outlined(label: &'static str, message: Option<Message>) -> Self {
        Self {
            style: ButtonStyle::Outlined,
            ..Self::filled(label, message)
        }
    }

    /// Only an icon.
    pub fn round(icon: &'static [u8], label: &'static str, message: Option<Message>) -> Self {
        Self {
            round: true,
            ..Self::tonal(label, message).icon(icon)
        }
    }

    pub fn icon(self, icon: &'static [u8]) -> Self {
        Self {
            icon: Some(icon),
            ..self
        }
    }
}

/// One of the options of a row.
pub fn option(title: impl Into<SharedString>, picked: bool, message: Message) -> Pick {
    let choice = Choice {
        title: title.into(),
        picked,
        ..Choice::default()
    };
    Pick { choice, message }
}

pub struct Pick {
    choice: Choice,
    message: Message,
}

impl Pick {
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.choice.detail = detail.into();
        self
    }

    pub fn color(mut self, color: Color) -> Self {
        self.choice.color = color;
        self
    }

    pub fn picture(mut self, picture: Option<Image>) -> Self {
        self.choice.picture = picture.unwrap_or_default();
        self
    }
}

/// A number set with a slider.
pub struct Slider {
    pub label: &'static str,
    /// The value as text.
    pub text: String,
    pub value: f32,
    pub range: (f32, f32),
    pub step: f32,
}

/// Something with a name, and what can be done with it.
#[derive(Default)]
pub struct Item {
    /// Tells it from others with the same name.
    pub key: String,
    pub name: String,
    pub detail: String,
    pub icon: Option<&'static [u8]>,
    pub picture: Option<Image>,
    /// At the end: a value, and a remark.
    pub text: String,
    pub remark: &'static str,
    pub badge: Option<(&'static str, Kind)>,
    /// In use: the icon stands out.
    pub active: bool,
    /// Chosen: the row is filled.
    pub chosen: bool,
    pub locked: bool,
    /// On the card itself, without a background.
    pub flat: bool,
    pub press: Option<Message>,
    /// Pressing it is not possible now; for a row that otherwise could be.
    pub disabled: bool,
    pub switch: Option<(bool, With<bool>)>,
    pub buttons: Vec<Button>,
}

/// A text field.
#[derive(Default)]
pub struct Field {
    pub title: String,
    pub detail: &'static str,
    /// Width beside the title; without one the field is below it.
    pub width: f32,
    pub text: String,
    pub placeholder: String,
    pub icon: Option<&'static [u8]>,
    pub secret: bool,
    pub invalid: bool,
    pub submit: Option<Message>,
    pub buttons: Vec<Button>,
}

fn glyph(icon: Option<&'static [u8]>) -> Image {
    icon.map(icons::glyph).unwrap_or_default()
}

impl Form {
    /// Starts a card; the rows that follow are in it.
    pub fn card(&mut self, title: &str) {
        let key = format!("{}/{title}", self.cards.len());
        self.keyed_card(key, title);
    }

    fn keyed_card(&mut self, key: String, title: &str) {
        self.cards.push(NewCard {
            key,
            title: title.into(),
            rows: Vec::new(),
        });
    }

    fn act(&mut self, action: Action) -> i32 {
        self.actions.push(action);
        i32::try_from(self.actions.len() - 1).unwrap_or(NONE)
    }

    fn press(&mut self, message: Option<Message>) -> i32 {
        message.map_or(NONE, |m| self.act(Action::Press(m)))
    }

    fn button(&mut self, button: Button) -> Act {
        Act {
            label: button.label.into(),
            icon: glyph(button.icon),
            round: button.round,
            style: button.style,
            enabled: button.message.is_some(),
            id: self.press(button.message),
        }
    }

    /// At most three.
    fn buttons(&mut self, buttons: Vec<Button>) -> [Act; 3] {
        let mut buttons = buttons.into_iter();
        [(); 3].map(|()| buttons.next().map(|b| self.button(b)).unwrap_or_default())
    }

    fn row(&mut self, kind: RowKind, key: &str, row: Row) {
        self.row_of(kind, key, row, Vec::new());
    }

    fn row_of(&mut self, kind: RowKind, key: &str, row: Row, choices: Vec<Choice>) {
        let row = Row {
            key: format!("{kind:?}/{key}").into(),
            kind,
            ..row
        };
        if self.cards.is_empty() {
            self.keyed_card(String::new(), "");
        }
        if let Some(card) = self.cards.last_mut() {
            card.rows.push((row, choices));
        }
    }

    fn titled(title: impl Into<SharedString>) -> Row {
        Row {
            title: title.into(),
            enabled: true,
            id: NONE,
            ..Row::default()
        }
    }

    pub fn hint(&mut self, text: impl Into<SharedString>) {
        self.row(RowKind::Hint, "", Self::titled(text));
    }

    pub fn error(&mut self, text: impl Into<SharedString>) {
        let mark = Kind::Err;
        let row = Self::titled(text);
        self.row(RowKind::Hint, "error", Row { mark, ..row });
    }

    pub fn text(&mut self, text: impl Into<SharedString>) {
        self.row(RowKind::Text, "", Self::titled(text));
    }

    pub fn heading(&mut self, title: &str, button: Option<Button>) {
        let a = button.map(|b| self.button(b)).unwrap_or_default();
        self.row(
            RowKind::Heading,
            title,
            Row {
                a,
                ..Self::titled(title)
            },
        );
    }

    pub fn toggle(&mut self, label: &str, on: bool, message: impl Fn(bool) -> Message + 'static) {
        self.toggle_with(None, label, on, message);
    }

    pub fn toggle_with(
        &mut self,
        icon: Option<&'static [u8]>,
        label: &str,
        on: bool,
        message: impl Fn(bool) -> Message + 'static,
    ) {
        let id = self.act(Action::Toggle(Box::new(message)));
        let icon = glyph(icon);
        let row = Self::titled(label);
        self.row(
            RowKind::Toggle,
            label,
            Row {
                id,
                on,
                icon,
                ..row
            },
        );
    }

    /// `changed` while it moves, `released` when it is let go.
    pub fn slider(
        &mut self,
        slider: Slider,
        changed: impl Fn(f32) -> Message + 'static,
        released: Option<Message>,
    ) {
        let id = self.act(Action::Slide(Box::new(changed), released));
        let row = Row {
            id,
            text: slider.text.into(),
            value: slider.value,
            minimum: slider.range.0,
            maximum: slider.range.1,
            step: slider.step,
            ..Self::titled(slider.label)
        };
        self.row(RowKind::Slider, slider.label, row);
    }

    /// Options as `kind`, with a title above chips.
    pub fn choose(&mut self, kind: RowKind, title: &str, picks: impl IntoIterator<Item = Pick>) {
        let choices = picks
            .into_iter()
            .map(|pick| Choice {
                id: self.act(Action::Press(pick.message)),
                ..pick.choice
            })
            .collect();
        self.row_of(kind, title, Self::titled(title), choices);
    }

    pub fn item(&mut self, item: Item) {
        let (switched, on) = (
            item.switch.is_some(),
            matches!(item.switch, Some((true, _))),
        );
        let id = match item.switch {
            Some((_, message)) => self.act(Action::Toggle(message)),
            None => self.press(item.press),
        };
        let [a, b, c] = self.buttons(item.buttons);
        let (badge, mark) = item.badge.unwrap_or_default();
        let key = format!("{}/{}", item.key, item.name);
        let row = Row {
            id,
            detail: item.detail.into(),
            icon: glyph(item.icon),
            picture: item.picture.unwrap_or_default(),
            text: item.text.into(),
            placeholder: item.remark.into(),
            badge: badge.into(),
            mark,
            picked: item.active,
            active: item.chosen,
            locked: item.locked,
            flat: item.flat,
            code: item.flat,
            enabled: !item.disabled,
            switched,
            on,
            a,
            b,
            c,
            ..Self::titled(item.name)
        };
        self.row(RowKind::Item, &key, row);
    }

    pub fn field(&mut self, field: Field, edited: impl Fn(String) -> Message + 'static) {
        let id = self.act(Action::Edit(Box::new(edited), field.submit));
        let [a, b, c] = self.buttons(field.buttons);
        let key = format!("{}/{}", field.title, field.placeholder);
        let row = Row {
            id,
            detail: field.detail.into(),
            span: field.width,
            text: field.text.into(),
            placeholder: field.placeholder.into(),
            icon: glyph(field.icon),
            secret: field.secret,
            invalid: field.invalid,
            a,
            b,
            c,
            ..Self::titled(field.title)
        };
        self.row(RowKind::Field, &key, row);
    }

    pub fn fact(&mut self, label: &str, value: impl Into<SharedString>, code: bool) {
        let text = value.into();
        let row = Self::titled(label);
        self.row(RowKind::Fact, label, Row { text, code, ..row });
    }

    /// Things to copy by hand, each with a label or an empty one.
    pub fn codes(&mut self, codes: &[(&str, &str)]) {
        let choices = codes.iter().map(|(label, code)| Choice {
            title: (*code).into(),
            detail: (*label).into(),
            ..Choice::default()
        });
        self.row_of(RowKind::Codes, "", Self::titled(""), choices.collect());
    }

    pub fn button_row(&mut self, buttons: Vec<Button>) {
        let key = buttons.first().map_or("", |b| b.label);
        let [a, b, c] = self.buttons(buttons);
        self.row(
            RowKind::Buttons,
            key,
            Row {
                a,
                b,
                c,
                ..Self::titled("")
            },
        );
    }

    pub fn about(&mut self, logo: &'static [u8], name: &str, version: String) {
        let icon = glyph(Some(logo));
        let text = version.into();
        let row = Self::titled(name);
        self.row(RowKind::About, "", Row { icon, text, ..row });
    }
}

/// The models of one card.
struct CardModels {
    key: SharedString,
    rows: Rc<VecModel<Row>>,
    /// The options of its rows, by the row's key.
    choices: HashMap<SharedString, Rc<VecModel<Choice>>>,
}

/// What the window shows now.
#[derive(Default)]
pub struct Shown {
    cards: Rc<VecModel<Card>>,
    models: RefCell<Vec<CardModels>>,
    actions: Rc<RefCell<Vec<Action>>>,
}

impl Shown {
    /// Gives `window` the cards, and sends what is done in it.
    pub fn attach(&self, window: &SettingsWindow, dispatch: &Dispatch<Message>) {
        window.set_cards(self.cards.clone().into());
        let controls = window.global::<Controls>();
        let (actions, dispatch) = (self.actions.clone(), dispatch.clone());
        let act = Rc::new(move |id: i32, input: Input| {
            let actions = actions.borrow();
            let action = usize::try_from(id).ok().and_then(|id| actions.get(id));
            if let Some(message) = action.and_then(|a| a.message(input)) {
                dispatch.send(message);
            }
        });
        let send = act.clone();
        controls.on_press(move |id| send(id, Input::Press));
        let send = act.clone();
        controls.on_toggle(move |id, on| send(id, Input::Toggle(on)));
        let send = act.clone();
        controls.on_slide(move |id, value| send(id, Input::Slide(value)));
        let send = act.clone();
        controls.on_slid(move |id| send(id, Input::Slid));
        let send = act.clone();
        controls.on_edit(move |id, text| send(id, Input::Edit(text.into())));
        controls.on_submit(move |id| act(id, Input::Submit));
    }

    /// Shows `form`; rows that stay keep their state.
    pub fn sync(&self, page: &str, form: Form) {
        *self.actions.borrow_mut() = form.actions;
        let mut models = self.models.borrow_mut();
        let mut old = std::mem::take(&mut *models);
        let mut cards = Vec::new();
        for card in form.cards {
            let key = SharedString::from(format!("{page}/{}", card.key));
            let mut own = match old.iter().position(|m| m.key == key) {
                Some(at) => old.swap_remove(at),
                None => CardModels {
                    key: key.clone(),
                    rows: Rc::default(),
                    choices: HashMap::new(),
                },
            };
            let mut choices = HashMap::new();
            let rows = card.rows.into_iter().map(|(row, new)| {
                if new.is_empty() {
                    return row;
                }
                let model = own.choices.remove(&row.key).unwrap_or_default();
                sync_model(&model, new);
                choices.insert(row.key.clone(), model.clone());
                Row {
                    choices: ModelRc::from(model),
                    ..row
                }
            });
            let rows = rows.collect();
            sync_keyed(&own.rows, rows, |row| row.key.clone());
            own.choices = choices;
            cards.push(Card {
                key,
                title: card.title.into(),
                rows: own.rows.clone().into(),
            });
            models.push(own);
        }
        sync_keyed(&self.cards, cards, |card| card.key.clone());
    }
}

/// What was done with a control.
enum Input {
    Press,
    Toggle(bool),
    Slide(f32),
    Slid,
    Edit(String),
    Submit,
}

impl Action {
    fn message(&self, input: Input) -> Option<Message> {
        match (self, input) {
            (Self::Press(message), Input::Press) => Some(message.clone()),
            (Self::Toggle(message), Input::Toggle(on)) => Some(message(on)),
            (Self::Slide(message, _), Input::Slide(value)) => Some(message(value)),
            (Self::Slide(_, released), Input::Slid) => released.clone(),
            (Self::Edit(message, _), Input::Edit(text)) => Some(message(text)),
            (Self::Edit(_, submit), Input::Submit) => submit.clone(),
            _ => None,
        }
    }
}
