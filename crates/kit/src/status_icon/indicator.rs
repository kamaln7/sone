//! A fixed-width template image so changing mute or volume never moves the status item.
use block2::RcBlock;
use objc2::{rc::Retained, runtime::Bool};
use objc2_app_kit::{
    NSBezierPath, NSColor, NSCompositingOperation, NSGraphicsContext, NSImage, NSLineCapStyle,
    NSStatusBarButton,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, ns_string};
use sone_units::Volume;

use crate::{APP_NAME, vm::Current};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Indicator {
    muted: bool,
    volume: Option<Volume>,
}

impl From<Option<&Current>> for Indicator {
    fn from(current: Option<&Current>) -> Self {
        let Some(room) = current.filter(|room| !room.offline()) else {
            return Self::default();
        };
        Self {
            muted: room.muted,
            volume: room.volume.value,
        }
    }
}

impl Indicator {
    fn description(self) -> String {
        let mute = if self.muted { ", muted" } else { "" };
        self.volume.map_or_else(
            || format!("{APP_NAME}{mute}, volume unavailable"),
            |volume| format!("{APP_NAME}{mute}, volume {volume}%"),
        )
    }

    pub(super) fn show(self, button: &NSStatusBarButton) {
        let description = NSString::from_str(&self.description());
        button.setToolTip(Some(&description));
        if let Some(image) = self.image() {
            image.setAccessibilityDescription(Some(&description));
            button.setImage(Some(&image));
        } else {
            button.setTitle(&NSString::from_str(APP_NAME));
        }
    }

    fn image(self) -> Option<Retained<NSImage>> {
        let symbol = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            ns_string!("hifispeaker.fill"),
            None,
        )?;
        let draw = RcBlock::new(move |_: NSRect| {
            let size = symbol.size();
            let scale = 18. / size.width.max(size.height);
            let (w, h) = (size.width * scale, size.height * scale);
            let x = if self.volume.is_some() { 9. } else { 12. };
            symbol.drawInRect_fromRect_operation_fraction(
                rect(x - w / 2., 9. - h / 2., w, h),
                NSRect::ZERO,
                NSCompositingOperation::SourceOver,
                1.,
            );
            if self.muted {
                slash(x);
            }
            if let Some(volume) = self.volume {
                meter(volume);
            }
            Bool::YES
        });
        let image =
            NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(24., 18.), false, &draw);
        image.setTemplate(true);
        Some(image)
    }
}

fn slash(center: f64) {
    let line = NSBezierPath::bezierPath();
    line.moveToPoint(NSPoint::new(center - 7., 16.));
    line.lineToPoint(NSPoint::new(center + 7., 2.));
    line.setLineCapStyle(NSLineCapStyle::Round);
    // Clear a narrow margin so the slash stays distinct in either menu bar appearance.
    if let Some(context) = NSGraphicsContext::currentContext() {
        context.saveGraphicsState();
        context.setCompositingOperation(NSCompositingOperation::Clear);
        line.setLineWidth(3.5);
        line.stroke();
        context.restoreGraphicsState();
    }
    NSColor::blackColor().setStroke();
    line.setLineWidth(1.6);
    line.stroke();
}

const fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

fn meter(volume: Volume) {
    const HEIGHT: f64 = 14.;
    let track = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
        rect(20., 2., 3., HEIGHT),
        1.5,
        1.5,
    );
    NSColor::colorWithWhite_alpha(0., 0.28).setFill();
    track.fill();
    track.addClip();
    let height = HEIGHT * f64::from(i16::from(volume)) / 100.;
    NSColor::blackColor().setFill();
    NSBezierPath::fillRect(rect(20., 2., 3., height));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::Fixture;

    #[test]
    fn muting_preserves_the_volume_that_will_be_restored() {
        let mut room = Fixture::Muted.vm().current.unwrap();
        let muted = Indicator::from(Some(&room));
        assert!(muted.muted);
        assert_eq!(muted.volume, Some(Volume::clamped(40)));
        room.muted = false;
        let audible = Indicator::from(Some(&room));
        assert!(!audible.muted);
        assert_eq!(audible.volume, muted.volume);
    }

    #[test]
    fn zero_is_a_reading_but_an_offline_room_has_no_meter() {
        let mut room = Fixture::Main.vm().current.unwrap();
        room.volume.value = Some(Volume::ZERO);
        assert_eq!(Indicator::from(Some(&room)).volume, Some(Volume::ZERO));
        room.picture = crate::vm::PictureState::Offline;
        assert_eq!(Indicator::from(Some(&room)), Indicator::default());
        assert_eq!(Indicator::from(None), Indicator::default());
    }
}
