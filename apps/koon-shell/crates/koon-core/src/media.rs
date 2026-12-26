//! What plays, for the `MediaCard` (`ui/media.slint`) of the panel and of the
//! lock screen.

use std::path::PathBuf;

use slint::Image;

use crate::dbus::mpris::{MediaInfo, PlaybackStatus};
use crate::pictures::{self, Pixels, Scalable};
use crate::ui::truncate;

/// Size of the album art in the card, and the radius of its corners.
const ART: u32 = 52;
const RADIUS: f32 = 8.0;
/// More of a title is never seen.
const LONGEST: usize = 200;

/// Names of the card's buttons.
pub mod strings {
    pub const PREVIOUS: &str = "Previous";
    pub const PLAY: &str = "Play";
    pub const PAUSE: &str = "Pause";
    pub const NEXT: &str = "Next";
}

/// The picture of a track: players write the next one to the same file.
type Source = (PathBuf, String);

/// Album art that has been read, and for what.
#[derive(Debug, Clone)]
pub struct Art(Source, Option<Pixels>);

/// A player and the picture of what it plays.
#[derive(Default)]
pub struct NowPlaying {
    info: Option<MediaInfo>,
    source: Option<Source>,
    art: Option<Scalable>,
}

impl NowPlaying {
    pub fn info(&self) -> Option<&MediaInfo> {
        self.info.as_ref()
    }

    /// Takes a new report. If it has another picture, that has to be read, and
    /// given to [`NowPlaying::show`].
    pub fn set(
        &mut self,
        info: Option<MediaInfo>,
    ) -> Option<impl Future<Output = Art> + Send + use<>> {
        let source = info
            .as_ref()
            .and_then(|i| Some((i.art.clone()?, format!("{}\n{}", i.album, i.title))));
        self.info = info;
        if source == self.source {
            return None;
        }
        // The old picture stays until the new one is there.
        if source.is_none() {
            self.art = None;
        }
        self.source.clone_from(&source);
        let source = source?;
        Some(async move {
            let path = source.0.clone();
            let size = ART * 2;
            let draw = move || {
                let picture = pictures::read(&path)?;
                Some(pictures::rounded(&picture, size, size, RADIUS * 2.0))
            };
            let drawn = tokio::task::spawn_blocking(draw).await;
            Art(source, drawn.ok().flatten())
        })
    }

    pub fn show(&mut self, Art(source, picture): Art) {
        if self.source.as_ref() == Some(&source) {
            self.art = picture.as_ref().map(Scalable::new);
        }
    }

    pub fn art(&self, scale: f32) -> Image {
        let art = self.art.as_ref().map(|art| art.at(ART as f32, scale));
        art.unwrap_or_default()
    }

    /// The two lines of the card.
    pub fn texts(&self) -> (String, String) {
        let Some(info) = &self.info else {
            return Default::default();
        };
        let or_player = |text: &str| match text {
            "" => truncate(&info.identity, LONGEST),
            text => truncate(text, LONGEST),
        };
        (or_player(&info.title), or_player(&info.artist))
    }

    pub fn is_playing(&self) -> bool {
        let info = self.info.as_ref();
        info.is_some_and(|i| i.status == PlaybackStatus::Playing)
    }
}

/// Defines `media`, which describes a [`NowPlaying`] for a `MediaCard`. The
/// root file must export `Media`.
#[macro_export]
macro_rules! media_bindings {
    () => {
        fn media(playing: &$crate::media::NowPlaying, scale: f32) -> Media {
            use $crate::media::strings;
            let (title, detail) = playing.texts();
            let is_playing = playing.is_playing();
            let toggle = if is_playing {
                strings::PAUSE
            } else {
                strings::PLAY
            };
            Media {
                title: title.into(),
                detail: detail.into(),
                art: playing.art(scale),
                playing: is_playing,
                has_previous: playing.info().is_some_and(|i| i.can_go_previous),
                has_next: playing.info().is_some_and(|i| i.can_go_next),
                previous: strings::PREVIOUS.into(),
                toggle: toggle.into(),
                next: strings::NEXT.into(),
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(title: &str, artist: &str, art: Option<&str>) -> MediaInfo {
        MediaInfo {
            player: "org.mpris.MediaPlayer2.test".into(),
            identity: "Player".into(),
            title: title.into(),
            artist: artist.into(),
            album: String::new(),
            art: art.map(Into::into),
            status: PlaybackStatus::Playing,
            can_go_previous: false,
            can_go_next: true,
        }
    }

    #[test]
    fn what_is_unknown_is_the_player() {
        let mut playing = NowPlaying::default();
        assert_eq!(playing.texts(), Default::default());
        let _ = playing.set(Some(track("", "", None)));
        assert_eq!(playing.texts(), ("Player".into(), "Player".into()));
        let _ = playing.set(Some(track("Song", "Band", None)));
        assert_eq!(playing.texts(), ("Song".into(), "Band".into()));
    }

    #[test]
    fn a_picture_is_read_once_for_each_track() {
        let mut playing = NowPlaying::default();
        let one = || Some(track("One", "Band", Some("/art.png")));
        assert!(playing.set(None).is_none());
        assert!(playing.set(one()).is_some());
        assert!(playing.set(one()).is_none(), "the same track again");
        assert!(
            playing
                .set(Some(track("Two", "Band", Some("/art.png"))))
                .is_some(),
            "the player may have written another picture to the file"
        );
        // One that was read for a track before comes too late.
        let picture = Pixels::new(4, 4);
        let old = ("/art.png".into(), "\nOne".into());
        playing.show(Art(old, Some(picture.clone())));
        assert_eq!(playing.art(1.0).size().width, 0);
        playing.show(Art(("/art.png".into(), "\nTwo".into()), Some(picture)));
        assert_eq!(playing.art(1.0).size().width, ART);
        assert!(playing.set(Some(track("Three", "", None))).is_none());
        assert_eq!(playing.art(1.0).size().width, 0);
    }
}
