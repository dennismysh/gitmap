//! Makes the popover's window look like the ones macOS opens from the menu bar.

/// Give the window rounded corners and a blurred view of what is behind it.
/// Returns whether it worked. If not, the app must draw its own background.
#[cfg(target_os = "macos")]
pub fn make_translucent(window: &impl raw_window_handle::HasWindowHandle) -> bool {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{
        NSAutoresizingMaskOptions, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial,
        NSVisualEffectState, NSVisualEffectView, NSWindowOrderingMode,
    };
    use raw_window_handle::RawWindowHandle;

    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let Ok(handle) = window.window_handle() else {
        return false;
    };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return false;
    };
    // SAFETY: the handle is borrowed from a live window, on the main thread
    let content: &NSView = unsafe { handle.ns_view.cast().as_ref() };
    // Views inside the content view would cover what egui draws, so the blur
    // goes behind it, in the view that holds it
    let Some(parent) = (unsafe { content.superview() }) else {
        return false;
    };

    let blur = NSVisualEffectView::initWithFrame(mtm.alloc(), content.frame());
    blur.setMaterial(NSVisualEffectMaterial::Popover);
    blur.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
    // GitMap has no Dock icon and is never the "active" app for long
    blur.setState(NSVisualEffectState::Active);
    blur.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    blur.setWantsLayer(true);
    let Some(layer) = blur.layer() else {
        return false;
    };
    layer.setCornerRadius(crate::ui::theme::WINDOW_RADIUS.into());
    layer.setMasksToBounds(true);
    parent.addSubview_positioned_relativeTo(&blur, NSWindowOrderingMode::Below, Some(content));
    if let Some(window) = content.window() {
        window.invalidateShadow();
    }
    true
}

#[cfg(not(target_os = "macos"))]
pub fn make_translucent(_window: &impl raw_window_handle::HasWindowHandle) -> bool {
    false
}

/// Make what egui draws on fit the window again.
///
/// The surface should follow the window by itself, but can keep its old size if
/// the window is resized while hidden outside the screen. macOS then stretches
/// it, which squeezes the page into a corner. Call this while drawing.
#[cfg(target_os = "macos")]
pub fn refresh_surface() {
    #[allow(deprecated)] // all of OpenGL is, but eframe draws with it
    if let Some(mtm) = objc2::MainThreadMarker::new() {
        if let Some(context) = objc2_app_kit::NSOpenGLContext::currentContext() {
            context.update(mtm);
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub fn refresh_surface() {}

/// Make the whole window see-through, or visible again. Call this while drawing.
#[cfg(target_os = "macos")]
pub fn set_see_through(see_through: bool) {
    #[allow(deprecated)] // all of OpenGL is, but eframe draws with it
    if let Some(mtm) = objc2::MainThreadMarker::new() {
        let view = objc2_app_kit::NSOpenGLContext::currentContext().and_then(|c| c.view(mtm));
        if let Some(window) = view.and_then(|view| view.window()) {
            window.setAlphaValue(if see_through { 0.0 } else { 1.0 });
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub fn set_see_through(_see_through: bool) {}
