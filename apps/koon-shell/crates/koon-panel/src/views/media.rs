//! What plays: a card for each player, in the colours of its picture.

use std::time::Duration;

use koon_core::connect;
use koon_core::dbus::mpris::{self, MediaCommand, PlaybackStatus, Player};
use koon_core::locale::text;
use koon_core::media::{Art, NowPlaying};
use koon_core::pictures::{self, Pixels};
use koon_core::ui::{refreshed, truncate};
use koon_core::wave;
use koon_m3::{Dispatch, Job, Task};
use koon_theme::{Mode, Palette, Seed, Style};
use slint::{ComponentHandle, Image, PlatformError};

use super::{blocking, quietly};
use crate::{MediaWindow, MediaWords, Message, Panel, PlayerCard, apply_look};

/// Of a card, with its border.
const CARD: (u32, u32) = (420, 140);
const ART: f32 = 114.;

#[derive(Debug, Clone)]
pub enum Event {
    Players(Vec<Player>),
    /// The picture of a player, and what was made of it.
    Art(String, Art, Option<Box<Scenery>>),
    Wave(Vec<f32>),
    Command(usize, MediaCommand),
    /// To a share of the track.
    Seek(usize, f32),
}

/// What a picture gives to its card.
#[derive(Debug, Clone)]
pub struct Scenery {
    backdrop: Pixels,
    palette: Option<Palette>,
}

struct Card {
    player: Player,
    art: NowPlaying,
    backdrop: Image,
    palette: Option<Palette>,
}

#[derive(Default)]
pub struct Media {
    cards: Vec<Card>,
    wave: String,
    follow: Option<Job>,
    listen: Option<Job>,
}

fn event(event: Event) -> Message {
    Message::View(super::Event::Media(event))
}

pub fn window(dispatch: &Dispatch<Message>) -> Result<MediaWindow, PlatformError> {
    let ui = MediaWindow::new()?;
    let command = |index: i32, command| event(Event::Command(index as usize, command));
    connect!(ui, dispatch, {
        on_leave() => Message::View(super::Event::Close),
        on_previous(index) => command(index, MediaCommand::Previous),
        on_toggle(index) => command(index, MediaCommand::PlayPause),
        on_next(index) => command(index, MediaCommand::Next),
        on_sought(index, to) => event(Event::Seek(index as usize, to)),
    });
    Ok(ui)
}

fn scenery(picture: &Pixels) -> Option<Box<Scenery>> {
    let backdrop = pictures::backdrop(picture, CARD.0 * 2, CARD.1 * 2, 38.)?;
    let bytes = picture.as_bytes().to_vec();
    let picture = pictures::from_rgba(picture.width(), picture.height(), bytes)?;
    let palette = Seed::from_image(&picture).map(|seed| Palette::new(seed, Style::default()));
    Some(Box::new(Scenery { backdrop, palette }))
}

/// Without what sites put before the title of a song: `[MV]`, `【…】`.
pub(crate) fn clean_title(title: &str) -> &str {
    const BRACKETS: [(char, char); 7] = [
        ('(', ')'),
        ('[', ']'),
        ('{', '}'),
        ('【', '】'),
        ('《', '》'),
        ('「', '」'),
        ('『', '』'),
    ];
    let mut rest = title.trim();
    for (open, close) in BRACKETS {
        if let Some(inner) = rest.strip_prefix(open)
            && let Some((_, after)) = inner.split_once(close)
            && !after.trim().is_empty()
        {
            rest = after.trim();
        }
    }
    rest
}

/// `1:23`, or `1:02:03`.
fn clock(time: Duration) -> String {
    let seconds = time.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

impl Media {
    pub fn close(&mut self) {
        *self = Self::default();
    }

    fn plays(&self) -> bool {
        let mut players = self.cards.iter().map(|c| &c.player.info);
        players.any(|p| p.status == PlaybackStatus::Playing)
    }

    /// Takes a new report; pictures that are not known yet are read.
    fn set(&mut self, players: Vec<Player>) -> Task<Message> {
        let mut old = std::mem::take(&mut self.cards);
        let mut tasks = Vec::new();
        for player in players {
            let name = &player.info.player;
            let known = old.iter().position(|c| c.player.info.player == *name);
            let mut card = match known {
                Some(at) => old.swap_remove(at),
                None => Card {
                    player: player.clone(),
                    art: NowPlaying::sized(ART, 8.),
                    backdrop: Image::default(),
                    palette: None,
                },
            };
            let changed = card.player.info.art != player.info.art;
            if changed {
                (card.backdrop, card.palette) = Default::default();
            }
            if let Some(read) = card.art.set(Some(player.info.clone())) {
                let name = name.clone();
                tasks.push(Task::perform(
                    async move {
                        let art = read.await;
                        let picture = art.picture().cloned();
                        let made = blocking(move || picture.as_ref().and_then(scenery)).await;
                        (art, made.flatten())
                    },
                    move |(art, made)| event(Event::Art(name, art, made)),
                ));
            }
            card.player = player;
            self.cards.push(card);
        }
        Task::batch(tasks)
    }
}

impl Panel {
    pub(super) fn open_media(&mut self) -> Task<Message> {
        let every = self.config.impulse.number("resources.updateInterval");
        let every = Duration::from_millis(every.clamp(1000., 60_000.) as u64);
        let (task, job) = Task::job(mpris::all_stream(every), |p| event(Event::Players(p)));
        self.views.media.follow = Some(job);
        task
    }

    pub(super) fn update_media(&mut self, message: Event) -> Task<Message> {
        let filter = self.config.impulse.enabled("media.filterDuplicatePlayers");
        let calm = self.look.calm;
        let media = &mut self.views.media;
        // A last report after it was closed.
        if media.follow.is_none() {
            return Task::none();
        }
        match message {
            Event::Players(players) => {
                let players = if filter {
                    mpris::without_duplicates(players)
                } else {
                    players
                };
                let art = media.set(players);
                if !media.plays() || calm {
                    media.listen = None;
                    media.wave.clear();
                } else if media.listen.is_none() {
                    let (task, job) = Task::job(wave::stream(), |p| event(Event::Wave(p)));
                    media.listen = Some(job);
                    return Task::batch([art, task]);
                }
                art
            }
            Event::Art(player, art, made) => {
                let card = media
                    .cards
                    .iter_mut()
                    .find(|c| c.player.info.player == player);
                if let Some(card) = card
                    && card.art.show(art)
                {
                    let (backdrop, palette) = made.map_or_else(Default::default, |m| {
                        (pictures::image(m.backdrop), m.palette)
                    });
                    (card.backdrop, card.palette) = (backdrop, palette);
                }
                Task::none()
            }
            Event::Wave(points) => {
                if media.listen.is_some() {
                    media.wave = wave::area(&points);
                }
                Task::none()
            }
            Event::Command(index, command) => match media.cards.get(index) {
                Some(card) => {
                    let player = card.player.info.player.clone();
                    quietly(async move { mpris::command(&player, command).await })
                }
                None => Task::none(),
            },
            Event::Seek(index, to) => match media.cards.get_mut(index) {
                Some(card) if card.player.can_seek => {
                    let to = card.player.length.mul_f32(to.clamp(0., 1.));
                    card.player.position = to;
                    quietly(mpris::seek(card.player.clone(), to))
                }
                _ => Task::none(),
            },
        }
    }

    pub fn sync_media(&self, ui: &MediaWindow) {
        apply_look(ui, &self.look);
        let scale = ui.window().scale_factor();
        ui.set_words(MediaWords {
            previous: text("Previous", "Önceki").into(),
            play: text("Play", "Çal").into(),
            pause: text("Pause", "Duraklat").into(),
            next: text("Next", "Sonraki").into(),
            position: text("Position", "Konum").into(),
            nothing: text("No active player", "Etkin oynatıcı yok").into(),
            hint: text(
                "Make sure your player has MPRIS support\nor try turning off duplicate player filtering",
                "Oynatıcının MPRIS desteklediğinden emin ol\nya da yinelenen oynatıcı süzgecini kapatmayı dene",
            )
            .into(),
        });
        let media = &self.views.media;
        ui.set_wave(media.wave.as_str().into());
        let cards = media.cards.iter().map(|card| {
            let Player {
                info,
                position,
                length,
                can_seek,
                ..
            } = &card.player;
            let palette = card.palette.as_ref().unwrap_or(&self.look.palette);
            let colors = match self.look.mode {
                Mode::Light => palette.light,
                Mode::Dark | Mode::System => palette.dark,
            };
            let (art, art_size) = card.art.art(scale);
            let title = match clean_title(&info.title) {
                "" => text("Untitled", "Adsız").to_owned(),
                title => truncate(title, 200),
            };
            let time = if length.is_zero() {
                clock(*position)
            } else {
                format!("{} / {}", clock(*position), clock(*length))
            };
            PlayerCard {
                title: title.into(),
                artist: truncate(&info.artist, 200).into(),
                time: time.into(),
                progress: if length.is_zero() {
                    0.
                } else {
                    position.div_duration_f32(*length).clamp(0., 1.)
                },
                playing: info.status == PlaybackStatus::Playing,
                can_seek: *can_seek,
                has_previous: info.can_go_previous,
                has_next: info.can_go_next,
                art,
                art_size,
                backdrop: card.backdrop.clone(),
                colors: colors.into(),
            }
        });
        ui.set_players(refreshed(ui.get_players(), cards.collect()));
    }
}

#[cfg(test)]
mod tests {
    use koon_core::dbus::mpris::{ArtUrl, MediaInfo};
    use koon_m3::App;
    use koon_m3::testing::Ui;
    use koon_theme::testing::settle;

    use super::super::View;
    use super::*;

    struct Shown(Panel);

    impl App for Shown {
        type Message = Message;
        type Window = MediaWindow;
        fn update(&mut self, message: Message) -> Task<Message> {
            self.0.update(message)
        }
        fn sync(&self, ui: &MediaWindow) {
            self.0.sync_media(ui);
        }
    }

    fn player(name: &str, title: &str, status: PlaybackStatus) -> Player {
        let info = MediaInfo {
            player: name.into(),
            identity: name.into(),
            title: title.into(),
            artist: "The Band".into(),
            album: String::new(),
            art: Some(ArtUrl::File("/art.png".into())),
            status,
            can_go_previous: false,
            can_go_next: true,
        };
        Player::new(info, Duration::from_secs(245), Duration::from_secs(83))
    }

    #[test]
    fn every_player_has_a_card_in_its_colours() {
        let mut ui = Ui::new(Shown(crate::tests::panel()), |_, d| window(&d));
        let _ = ui
            .app
            .0
            .update_view(super::super::Event::Toggle(View::Media));
        ui.sync();
        ui.window.invoke_opening();
        settle();
        ui.shot("media-none", 440., 140.);
        assert!(ui.shows("No active player"));
        let one = player(
            "a",
            "[MV] A Song with a Long Name That Goes On",
            PlaybackStatus::Playing,
        );
        let two = player("b", "Podcast", PlaybackStatus::Paused);
        ui.send(event(Event::Players(vec![one, two])));
        let mut picture = Pixels::new(312, 312);
        for (i, p) in picture.make_mut_slice().iter_mut().enumerate() {
            let (x, y) = ((i % 312) as u8 / 2, (i / 312 / 2) as u8);
            *p = slint::Rgba8Pixel::new(220 - y, 60 + x / 2, 40 + y, 255);
        }
        // As its answer comes from the task.
        let card = &mut ui.app.0.views.media.cards[0];
        let made = scenery(&picture).unwrap();
        (card.backdrop, card.palette) = (pictures::image(made.backdrop), made.palette);
        let line: Vec<f32> = (0..50).map(|i| (i as f32 / 6.).sin().abs() * 0.8).collect();
        ui.send(event(Event::Wave(line)));
        settle();
        ui.shot("media", 440., 310.);
        assert!(ui.shows("A Song with a Long Name That Goes On"));
        assert!(ui.press("Next").len() == 1);
        ui.send(event(Event::Seek(0, 0.5)));
        assert_eq!(ui.app.0.views.media.cards[0].player.position.as_secs(), 122);
        let _ = ui.app.0.close_view();
        assert!(
            ui.app.0.views.media.follow.is_none(),
            "nothing is read while it is closed"
        );
    }

    #[test]
    fn titles_and_times_are_short() {
        assert_eq!(clean_title("【MV】 Song (Live)"), "Song (Live)");
        assert_eq!(clean_title("(Song)"), "(Song)");
        assert_eq!(clock(Duration::from_secs(83)), "1:23");
        assert_eq!(clock(Duration::from_secs(3723)), "1:02:03");
    }
}
