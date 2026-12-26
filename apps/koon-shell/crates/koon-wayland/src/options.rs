//! What a layer surface looks like to the compositor.

use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, Layer, LayerSurface,
};

/// One side of a surface.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Length {
    /// From one anchored edge to the other. Needs both anchors.
    #[default]
    Fill,
    /// Logical pixels.
    Px(u32),
    /// The preferred size of the component. The surface follows it, so do not
    /// animate what it depends on.
    Content,
}

/// Distance from the anchored screen edges, in logical pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Margin {
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub left: i32,
}

/// An area of a surface, in logical pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Where a surface takes the pointer; it passes through elsewhere.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum InputRegion {
    #[default]
    Everywhere,
    /// Only here. An empty list lets all clicks through.
    Only(Vec<Rect>),
}

/// The screen a surface appears on. Used when the surface is shown.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum OutputChoice {
    /// The compositor chooses, usually the screen in use.
    #[default]
    Active,
    /// By connector name, such as `eDP-1`.
    Named(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerOptions {
    /// Identifies the surface to the compositor, for example for its blur
    /// rules. Used when the surface is shown.
    pub namespace: String,
    pub layer: Layer,
    pub anchor: Anchor,
    pub width: Length,
    pub height: Length,
    /// Space kept free of windows at the anchored edge. `-1` ignores the
    /// space that other surfaces keep free.
    pub exclusive_zone: i32,
    pub margin: Margin,
    pub keyboard: KeyboardInteractivity,
    pub input: InputRegion,
    pub output: OutputChoice,
}

impl LayerOptions {
    /// A surface as large as its component, without a keyboard.
    pub fn new(namespace: &str) -> Self {
        Self {
            namespace: namespace.to_owned(),
            layer: Layer::Top,
            anchor: Anchor::empty(),
            width: Length::Content,
            height: Length::Content,
            exclusive_zone: 0,
            margin: Margin::default(),
            keyboard: KeyboardInteractivity::None,
            input: InputRegion::Everywhere,
            output: OutputChoice::Active,
        }
    }

    /// Covers the screen, over the panel too, and takes the keyboard.
    pub fn overlay(namespace: &str) -> Self {
        Self {
            layer: Layer::Overlay,
            anchor: Anchor::all(),
            width: Length::Fill,
            height: Length::Fill,
            exclusive_zone: -1,
            keyboard: KeyboardInteractivity::Exclusive,
            ..Self::new(namespace)
        }
    }

    /// The size to ask for: `0` lets the compositor choose along an axis with
    /// both anchors. An axis without both must not be `0`.
    pub(crate) fn request(&self, content: (u32, u32)) -> (u32, u32) {
        let axis = |length, content: u32, both: Anchor| match length {
            Length::Fill if self.anchor.contains(both) => 0,
            Length::Fill | Length::Content => content.max(1),
            Length::Px(px) => px.max(1),
        };
        (
            axis(self.width, content.0, Anchor::LEFT | Anchor::RIGHT),
            axis(self.height, content.1, Anchor::TOP | Anchor::BOTTOM),
        )
    }

    /// Sends everything that can change while the surface is shown, except the
    /// input region. Takes effect with the next commit.
    pub(crate) fn apply(&self, surface: &LayerSurface, content: (u32, u32)) {
        let (width, height) = self.request(content);
        let Margin {
            top,
            right,
            bottom,
            left,
        } = self.margin;
        // `set_layer` came with version 2; the layer is also set at creation.
        if surface.kind_version() >= 2 {
            surface.set_layer(self.layer);
        }
        surface.set_anchor(self.anchor);
        surface.set_size(width, height);
        surface.set_exclusive_zone(self.exclusive_zone);
        surface.set_margin(top, right, bottom, left);
        surface.set_keyboard_interactivity(self.keyboard);
    }
}

trait KindVersion {
    fn kind_version(&self) -> u32;
}

impl KindVersion for LayerSurface {
    fn kind_version(&self) -> u32 {
        use smithay_client_toolkit::shell::wlr_layer::SurfaceKind;
        use wayland_client::Proxy;
        debug_assert!(self.wl_surface().is_alive());
        match self.kind() {
            SurfaceKind::Wlr(surface) => surface.version(),
            _ => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_for_a_size_only_where_the_anchors_leave_it_open() {
        let bar = LayerOptions {
            anchor: Anchor::TOP | Anchor::LEFT | Anchor::RIGHT,
            width: Length::Fill,
            height: Length::Px(34),
            ..LayerOptions::new("bar")
        };
        assert_eq!(bar.request((500, 500)), (0, 34));
        assert_eq!(LayerOptions::overlay("prompt").request((500, 500)), (0, 0));
        assert_eq!(LayerOptions::new("toast").request((360, 90)), (360, 90));
        // The protocol forbids 0 on an axis without both anchors.
        let odd = LayerOptions {
            width: Length::Fill,
            ..LayerOptions::new("odd")
        };
        assert_eq!(odd.request((0, 0)), (1, 1));
    }
}
