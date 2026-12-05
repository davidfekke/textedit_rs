//! Shared geometry for painting and interacting with the editor scrollbars.

use gpui::{Bounds, Pixels, Point, Size, point, px, size};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ScrollbarAxis {
    Vertical,
    Horizontal,
}

impl ScrollbarAxis {
    pub fn position(self, point: Point<Pixels>) -> f32 {
        f32::from(match self {
            Self::Vertical => point.y,
            Self::Horizontal => point.x,
        })
    }

    fn length(self, size: Size<Pixels>) -> f32 {
        f32::from(match self {
            Self::Vertical => size.height,
            Self::Horizontal => size.width,
        })
    }
}

#[derive(Clone, Copy)]
pub struct Scrollbar {
    pub axis: ScrollbarAxis,
    pub track: Bounds<Pixels>,
    pub thumb: Bounds<Pixels>,
    max_scroll: f32,
}

impl Scrollbar {
    pub fn new(
        axis: ScrollbarAxis,
        track: Bounds<Pixels>,
        content_length: Pixels,
        scroll: f32,
    ) -> Option<Self> {
        let track_length = axis.length(track.size);
        let content_length = f32::from(content_length);
        if track_length <= 0.0 || content_length <= track_length {
            return None;
        }

        let max_scroll = content_length - track_length;
        let thumb_length = (track_length * track_length / content_length)
            .max(20.0)
            .min(track_length);
        // A minimum-size thumb must still end exactly at the track's end.
        let travel = track_length - thumb_length;
        let offset = px(scroll.clamp(0.0, max_scroll) / max_scroll * travel);
        let thumb = match axis {
            ScrollbarAxis::Vertical => Bounds::new(
                track.origin + point(px(2.0), offset),
                size(px(6.0), px(thumb_length)),
            ),
            ScrollbarAxis::Horizontal => Bounds::new(
                track.origin + point(offset, px(2.0)),
                size(px(thumb_length), px(6.0)),
            ),
        };
        Some(Self {
            axis,
            track,
            thumb,
            max_scroll,
        })
    }

    pub fn thumb_length(self) -> f32 {
        self.axis.length(self.thumb.size)
    }

    pub fn scroll_for_pointer(self, position: Point<Pixels>, grab_offset: f32) -> f32 {
        let travel = self.axis.length(self.track.size) - self.thumb_length();
        if travel <= 0.0 {
            return 0.0;
        }
        let offset = self.axis.position(position)
            - self.axis.position(self.track.origin)
            - grab_offset.min(self.thumb_length());
        (offset / travel).clamp(0.0, 1.0) * self.max_scroll
    }
}

#[derive(Clone, Copy)]
pub struct ScrollbarDrag {
    pub axis: ScrollbarAxis,
    pub grab_offset: f32,
}
