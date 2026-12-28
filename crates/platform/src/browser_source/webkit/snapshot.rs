//! The pictures of a page: asked for, and read when they come.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::rc::Rc;
use std::time::Instant;

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2_app_kit::NSImage;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    kCGColorSpaceSRGB, CGBitmapContextCreate, CGColorSpace, CGContext, CGImageAlphaInfo,
    CGImageByteOrderInfo,
};
use objc2_foundation::NSError;
use objc2_web_kit::{WKSnapshotConfiguration, WKWebView};

use super::Shared;
use crate::browser_source::host::straighten;

/// Ask `view` for its picture, put in `shared` once it comes.
pub(super) fn ask(main: MainThreadMarker, view: &WKWebView, size: (u32, u32), shared: &Rc<Shared>) {
    let document = shared.document.get();
    let asked = Instant::now();
    shared.asked.set(Some(asked));
    let answer = Rc::clone(shared);
    let taken = RcBlock::new(move |image: *mut NSImage, _: *mut NSError| {
        // One given up may still come, and be of the page before.
        if answer.asked.get() != Some(asked) {
            return;
        }
        answer.asked.set(None);
        if answer.document.get() != document {
            return;
        }
        // SAFETY: WebKit gives an image that lives for this call, or none.
        let rows = unsafe { image.as_ref() }.and_then(|image| read(image, size));
        if rows.is_some() {
            *answer.picture.borrow_mut() = rows;
        }
    });
    // SAFETY: on the main thread, where the block is called too, for a
    // live view.
    unsafe {
        let configuration = WKSnapshotConfiguration::new(main);
        // What is on the page now, without waiting for its next change.
        configuration.setAfterScreenUpdates(false);
        view.takeSnapshotWithConfiguration_completionHandler(Some(&configuration), &taken);
    }
}

/// The rows of straight BGRA of `image`, drawn at `width` by `height`.
fn read(image: &NSImage, (width, height): (u32, u32)) -> Option<Vec<u8>> {
    let (columns, lines) = (width as usize, height as usize);
    let mut rows = vec![0; columns * lines * 4];
    // SAFETY: the whole image is asked for, with no hint.
    let image =
        unsafe { image.CGImageForProposedRect_context_hints(std::ptr::null_mut(), None, None) }?;
    // SAFETY: a constant of the system.
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))?;
    // SAFETY: `rows` holds `lines` lines of `columns` pixels of four bytes,
    // and outlives the context, dropped below before it is read.
    let context = unsafe {
        CGBitmapContextCreate(
            rows.as_mut_ptr().cast(),
            columns,
            lines,
            8,
            columns * 4,
            Some(&space),
            CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0,
        )
    }?;
    let whole = CGRect::new(
        CGPoint::new(0.0, 0.0),
        CGSize::new(f64::from(width), f64::from(height)),
    );
    CGContext::draw_image(Some(&context), whole, Some(&image));
    drop(context);
    straighten(&mut rows);
    Some(rows)
}
