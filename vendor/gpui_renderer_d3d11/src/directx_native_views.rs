//! Content of the platform shown beneath a window's GPUI content.
//!
//! Not part of GPUI 0.3.0 as published: added for Open Record, see
//! `vendor/README.md`. GPUI has native views on macOS only; this gives them
//! to Windows for one kind of view, a DirectComposition content such as a
//! swap chain made with `CreateSwapChainForComposition`.
//!
//! The window's composition target shows one tree: a root, GPUI's own swap
//! chain in front, and behind it one visual per native view. Where a scene
//! paints a native view, the renderer erases what was painted before it
//! (see `DirectXRenderPipelines::native_view_holes`), so the content behind
//! shows through and whatever the scene paints afterwards covers it.

use anyhow::Result;
use gpui::{Hsla, NativeViewId, PaintNativeView, Quad, Scene};
use windows::{
    Win32::Graphics::{
        Direct3D11::{
            D3D11_BLEND_DESC, D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_OP_ADD, D3D11_BLEND_ZERO,
            D3D11_COLOR_WRITE_ENABLE_ALL, ID3D11BlendState, ID3D11Device,
        },
        DirectComposition::{
            DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR, IDCompositionDevice,
            IDCompositionRectangleClip, IDCompositionScaleTransform, IDCompositionVisual,
        },
        Dxgi::IDXGISwapChain1,
    },
    core::{IUnknown, Interface},
};

/// The native views attached to one window.
#[derive(Default)]
pub(crate) struct NativeViews {
    slots: Vec<Slot>,
    /// Visuals of views that were detached while shown. They leave the
    /// tree with the next frame, which no longer has their hole: taken
    /// away at once, the frame on screen would show nothing through it.
    gone: Vec<IDCompositionVisual>,
}

struct Slot {
    id: NativeViewId,
    content: IUnknown,
    /// Made when the view is first painted, and again after a lost device.
    visuals: Option<Visuals>,
    /// Where the view is shown; `None` while no scene paints it.
    placed: Option<Placement>,
}

/// A visual that clips, and inside it the one that holds the content.
struct Visuals {
    clipped: IDCompositionVisual,
    clip: IDCompositionRectangleClip,
    shown: IDCompositionVisual,
    scale: IDCompositionScaleTransform,
}

/// Where a view is in the window, in device pixels.
#[derive(Clone, Copy, PartialEq)]
struct Placement {
    /// Left, top, width and height of what is not clipped away.
    visible: [f32; 4],
    /// The view's corner, from the corner of what is visible.
    origin: [f32; 2],
    /// From the content's own size to the view's.
    scale: [f32; 2],
}

impl NativeViews {
    pub(crate) fn attach(&mut self, id: NativeViewId, content: IUnknown) {
        self.slots.push(Slot {
            id,
            content,
            visuals: None,
            placed: None,
        });
    }

    /// Forgets the view. What shows it leaves the tree when the next
    /// scene is placed.
    pub(crate) fn detach(&mut self, id: NativeViewId) {
        let Some(at) = self.slots.iter().position(|slot| slot.id == id) else {
            return;
        };
        let slot = self.slots.swap_remove(at);
        if let (Some(visuals), Some(_)) = (slot.visuals, slot.placed) {
            self.gone.push(visuals.clipped);
        }
    }

    /// The composition device is gone, and with it every visual made on it.
    pub(crate) fn forget_visuals(&mut self) {
        for slot in &mut self.slots {
            slot.visuals = None;
            slot.placed = None;
        }
        self.gone.clear();
    }

    /// Puts every view where `scene` paints it, behind all that `root`
    /// already shows, and takes away those it does not paint.
    pub(crate) fn place(
        &mut self,
        scene: &Scene,
        device: &IDCompositionDevice,
        root: &IDCompositionVisual,
        window: &IDCompositionVisual,
    ) -> Result<()> {
        let mut changed = false;
        for visual in self.gone.drain(..) {
            unsafe { root.RemoveVisual(&visual)? };
            changed = true;
        }
        for slot in &mut self.slots {
            let wanted = scene
                .native_views
                .iter()
                .find(|painted| painted.id == slot.id)
                .and_then(|painted| placement(painted, &slot.content));
            if wanted == slot.placed {
                continue;
            }
            match wanted {
                Some(wanted) => {
                    let visuals = match &slot.visuals {
                        Some(visuals) => visuals,
                        None => slot.visuals.insert(Visuals::new(device, &slot.content)?),
                    };
                    if slot.placed.is_none() {
                        // Behind the window's own content. With no reference
                        // visual, `false` would mean in front of them all.
                        unsafe { root.AddVisual(&visuals.clipped, false, window)? };
                    }
                    visuals.place(wanted)?;
                }
                None => {
                    if let Some(visuals) = &slot.visuals {
                        unsafe { root.RemoveVisual(&visuals.clipped)? };
                    }
                }
            }
            slot.placed = wanted;
            changed = true;
        }
        if changed {
            unsafe { device.Commit()? };
        }
        Ok(())
    }
}

impl Visuals {
    fn new(device: &IDCompositionDevice, content: &IUnknown) -> Result<Self> {
        unsafe {
            let clipped = device.CreateVisual()?;
            let clip = device.CreateRectangleClip()?;
            clipped.SetClip(&clip)?;
            let shown = device.CreateVisual()?;
            let scale = device.CreateScaleTransform()?;
            shown.SetTransform(&scale)?;
            shown.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR)?;
            shown.SetContent(content)?;
            clipped.AddVisual(&shown, false, None::<&IDCompositionVisual>)?;
            Ok(Self {
                clipped,
                clip,
                shown,
                scale,
            })
        }
    }

    fn place(&self, at: Placement) -> Result<()> {
        let [left, top, width, height] = at.visible;
        unsafe {
            self.clipped.SetOffsetX2(left)?;
            self.clipped.SetOffsetY2(top)?;
            self.clip.SetLeft2(0.0)?;
            self.clip.SetTop2(0.0)?;
            self.clip.SetRight2(width)?;
            self.clip.SetBottom2(height)?;
            self.shown.SetOffsetX2(at.origin[0])?;
            self.shown.SetOffsetY2(at.origin[1])?;
            self.scale.SetScaleX2(at.scale[0])?;
            self.scale.SetScaleY2(at.scale[1])?;
        }
        Ok(())
    }
}

/// Where `painted` puts `content`, or nothing when it is clipped away whole.
fn placement(painted: &PaintNativeView, content: &IUnknown) -> Option<Placement> {
    let bounds = painted.bounds;
    let visible = bounds.intersect(&painted.content_mask.bounds);
    if visible.is_empty() {
        return None;
    }
    // A swap chain is stretched over the view; any other content is shown
    // at its own size.
    let scale = content
        .cast::<IDXGISwapChain1>()
        .ok()
        .and_then(|swap_chain| unsafe { swap_chain.GetDesc1() }.ok())
        .filter(|desc| desc.Width > 0 && desc.Height > 0)
        .map_or([1.0, 1.0], |desc| {
            [
                bounds.size.width.0 / desc.Width as f32,
                bounds.size.height.0 / desc.Height as f32,
            ]
        });
    Some(Placement {
        visible: [
            visible.origin.x.0,
            visible.origin.y.0,
            visible.size.width.0,
            visible.size.height.0,
        ],
        origin: [
            bounds.origin.x.0 - visible.origin.x.0,
            bounds.origin.y.0 - visible.origin.y.0,
        ],
        scale,
    })
}

/// One quad per native view of `scene`, in the scene's order, that covers
/// the view: drawn with [`create_hole_blend_state`] it erases what is under
/// it.
pub(crate) fn holes(scene: &Scene) -> Vec<Quad> {
    scene
        .native_views
        .iter()
        .map(|painted| Quad {
            order: painted.order,
            bounds: painted.bounds,
            content_mask: painted.content_mask,
            background: Hsla::black().into(),
            corner_radii: painted.corner_radii,
            ..Quad::default()
        })
        .collect()
}

/// What is drawn multiplies the target by one minus its alpha, color and
/// alpha alike: an opaque quad leaves transparent black, through which the
/// window's composition shows what is behind GPUI's swap chain.
pub(crate) fn create_hole_blend_state(device: &ID3D11Device) -> Result<ID3D11BlendState> {
    let mut desc = D3D11_BLEND_DESC::default();
    desc.RenderTarget[0].BlendEnable = true.into();
    desc.RenderTarget[0].BlendOp = D3D11_BLEND_OP_ADD;
    desc.RenderTarget[0].BlendOpAlpha = D3D11_BLEND_OP_ADD;
    desc.RenderTarget[0].SrcBlend = D3D11_BLEND_ZERO;
    desc.RenderTarget[0].SrcBlendAlpha = D3D11_BLEND_ZERO;
    desc.RenderTarget[0].DestBlend = D3D11_BLEND_INV_SRC_ALPHA;
    desc.RenderTarget[0].DestBlendAlpha = D3D11_BLEND_INV_SRC_ALPHA;
    desc.RenderTarget[0].RenderTargetWriteMask = D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8;
    unsafe {
        let mut state = None;
        device.CreateBlendState(&desc, Some(&mut state))?;
        Ok(state.unwrap())
    }
}
