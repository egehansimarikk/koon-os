//! What plays, for the `MediaCard` (`ui/media.slint`) of the panel and of the
//! lock screen.

use slint::Image;

use crate::art::{self, Request, Source};
use crate::dbus::mpris::{ArtUrl, MediaInfo, PlaybackStatus};
use crate::pictures::{Cover, Pixels};
use crate::ui::truncate;

/// Size of the album art in the card, and the radius of its corners.
const ART: f32 = 52.0;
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

/// Album art that has been read, and for what.
#[derive(Debug, Clone)]
pub struct Art(Source, Option<Pixels>);

impl Art {
    pub fn picture(&self) -> Option<&Pixels> {
        self.1.as_ref()
    }
}

/// A player and the picture of what it plays.
pub struct NowPlaying {
    info: Option<MediaInfo>,
    source: Option<Source>,
    art: Option<Cover>,
    request: Request,
    offline: bool,
    /// Size and radius of the picture.
    size: (f32, f32),
}

impl Default for NowPlaying {
    fn default() -> Self {
        Self::sized(ART, RADIUS)
    }
}

impl NowPlaying {
    /// One with a picture of `size` logical pixels.
    pub fn sized(size: f32, radius: f32) -> Self {
        Self {
            info: None,
            source: None,
            art: None,
            request: Request::default(),
            offline: false,
            size: (size, radius),
        }
    }

    /// One that shows only pictures on this computer, for the lock screen: it
    /// loads nothing from the network.
    pub fn offline() -> Self {
        Self {
            offline: true,
            ..Self::default()
        }
    }

    pub fn info(&self) -> Option<&MediaInfo> {
        self.info.as_ref()
    }

    /// Takes a new report. If it has another picture, that has to be read, and
    /// given to [`NowPlaying::show`].
    pub fn set(
        &mut self,
        info: Option<MediaInfo>,
    ) -> Option<impl Future<Output = Art> + Send + use<>> {
        let source = info.as_ref().and_then(|i| match i.art.clone()? {
            // Players write the next picture to the same file.
            ArtUrl::File(path) => Some(Source::File(path, format!("{}\n{}", i.album, i.title))),
            ArtUrl::Remote(_) if self.offline => None,
            ArtUrl::Remote(url) => Some(Source::Remote(url)),
        });
        self.info = info;
        if source == self.source {
            return None;
        }
        // What was asked for before is not wanted any more.
        let ticket = self.request.next();
        self.source.clone_from(&source);
        // The old picture stays until a file is read. The network may take
        // seconds, in which it would be that of another track.
        if !matches!(source, Some(Source::File(..))) {
            self.art = None;
        }
        let source = source?;
        if let Source::Remote(url) = &source
            && let Some(picture) = art::cached(url)
        {
            self.art = Some(Cover::new(&picture, self.size.0, self.size.1));
            return None;
        }
        Some(async move {
            let picture = art::load(&source, ticket).await;
            Art(source, picture)
        })
    }

    /// Whether it was still wanted.
    pub fn show(&mut self, Art(source, picture): Art) -> bool {
        let wanted = self.source.as_ref() == Some(&source);
        if wanted {
            let (size, radius) = self.size;
            self.art = picture.as_ref().map(|p| Cover::new(p, size, radius));
        }
        wanted
    }

    /// The picture and its size in logical pixels. Without one, both are empty.
    pub fn art(&self, scale: f32) -> (Image, f32) {
        let art = self.art.as_ref().map(|art| art.at(scale));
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
            let (art, art_size) = playing.art(scale);
            let toggle = if is_playing {
                strings::PAUSE
            } else {
                strings::PLAY
            };
            Media {
                title: title.into(),
                detail: detail.into(),
                art,
                art_size,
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
            art: art.map(|path| ArtUrl::File(path.into())),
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
        let art = |title: &str| Source::File("/art.png".into(), format!("\n{title}"));
        playing.show(Art(art("One"), Some(picture.clone())));
        assert_eq!(playing.art(1.0).0.size().width, 0);
        playing.show(Art(art("Two"), Some(picture)));
        assert_eq!(playing.art(1.0).0.size().width, 4, "not enlarged");
        assert!(playing.set(Some(track("Three", "", None))).is_none());
        assert_eq!(playing.art(1.0).0.size().width, 0);
    }

    #[test]
    fn a_track_without_a_picture_shows_the_note() {
        let mut playing = NowPlaying::default();
        let _ = playing.set(Some(track("One", "", Some("/art.png"))));
        let source = |title: &str| Source::File("/art.png".into(), format!("\n{title}"));
        playing.show(Art(source("One"), Some(Pixels::new(80, 80))));
        assert_eq!(playing.art(1.0).1, 52.0);
        // The next one cannot be read.
        let _ = playing.set(Some(track("Two", "", Some("/art.png"))));
        playing.show(Art(source("Two"), None));
        assert_eq!(playing.art(1.0).1, 0.0);
    }

    #[test]
    fn a_remote_picture_never_belongs_to_another_track() {
        let remote = |url: &str| {
            let mut info = track("Song", "", None);
            info.art = Some(ArtUrl::Remote(url.into()));
            Some(info)
        };
        let mut playing = NowPlaying::default();
        assert!(playing.set(remote("http://a.test/1")).is_some());
        let first = Source::Remote("http://a.test/1".into());
        playing.show(Art(first.clone(), Some(Pixels::new(80, 80))));
        assert_eq!(playing.art(1.0).1, 52.0);
        assert!(playing.set(remote("http://a.test/2")).is_some());
        assert_eq!(playing.art(1.0).1, 0.0, "not the old one while it loads");
        playing.show(Art(first, Some(Pixels::new(80, 80))));
        assert_eq!(playing.art(1.0).1, 0.0, "too late");

        let mut locked = NowPlaying::offline();
        assert!(locked.set(remote("http://a.test/1")).is_none());
    }
}
